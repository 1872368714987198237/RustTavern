use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Mutex, MutexGuard, Notify};
use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;
use tt_domain::errors::DomainError;
use tt_ports::repositories::chat_repository::ChatRepository;
use tt_ports::repositories::group_chat_repository::GroupChatRepository;

use crate::dto::chat_history_dto::{ChatHistoryLocator, CurrentCommitReason};
use crate::errors::ApplicationError;
use crate::services::chat_file_validation::{
    validate_character_path_component, validate_chat_file_name, validate_chat_history_locator,
};

mod state;
#[cfg(test)]
mod tests;

use state::{CoordinatorState, NoteOutcome, WorkerDecision};

const DEFAULT_QUIET_PERIOD: Duration = Duration::from_secs(2);
const DEFAULT_MINIMUM_INTERVAL: Duration = Duration::from_secs(5 * 60);
const DEFAULT_MAX_PENDING: usize = 32;

/// Owns automatic chat-history scheduling. Current writes only report successful
/// commits; this service coalesces them and performs history copies off the write path.
pub struct ChatHistoryCoordinator {
    chat_repository: Arc<dyn ChatRepository>,
    group_chat_repository: Arc<dyn GroupChatRepository>,
    state: Mutex<CoordinatorState>,
    wake: Notify,
    execution_gate: Mutex<()>,
    quiet_period: Duration,
    minimum_interval: Duration,
    max_pending: usize,
}

impl ChatHistoryCoordinator {
    pub fn new(
        chat_repository: Arc<dyn ChatRepository>,
        group_chat_repository: Arc<dyn GroupChatRepository>,
    ) -> Self {
        Self {
            chat_repository,
            group_chat_repository,
            state: Mutex::new(CoordinatorState::new(Instant::now())),
            wake: Notify::new(),
            execution_gate: Mutex::new(()),
            quiet_period: DEFAULT_QUIET_PERIOD,
            minimum_interval: DEFAULT_MINIMUM_INTERVAL,
            max_pending: DEFAULT_MAX_PENDING,
        }
    }

    pub async fn generation_started(
        &self,
        locator: ChatHistoryLocator,
    ) -> Result<(), ApplicationError> {
        validate_chat_history_locator(&locator)?;
        let mut state = self.state.lock().await;
        let replaced_stale_generation = state.begin_generation(locator);
        drop(state);
        if replaced_stale_generation {
            tracing::warn!("Replacing stale outer chat-history generation state");
        }
        self.wake.notify_one();
        Ok(())
    }

    pub async fn generation_finished(
        &self,
        locator: ChatHistoryLocator,
    ) -> Result<(), ApplicationError> {
        validate_chat_history_locator(&locator)?;
        let mut state = self.state.lock().await;
        let outcome = state.finish_generation(
            &locator,
            Instant::now(),
            self.quiet_period,
            self.max_pending,
        )?;
        drop(state);
        if outcome == NoteOutcome::PendingCapacityReached {
            tracing::warn!(
                max_pending = self.max_pending,
                "Automatic chat-history queue is full; skipping a completed generation"
            );
        }
        self.wake.notify_one();
        Ok(())
    }

    /// Report a current commit only after its repository operation has succeeded.
    /// History scheduling remains best-effort and never changes current-write results.
    pub async fn note_current_committed(
        &self,
        locator: ChatHistoryLocator,
        reason: CurrentCommitReason,
    ) {
        let mut state = self.state.lock().await;
        let outcome = state.note_commit(
            locator,
            reason,
            Instant::now(),
            self.quiet_period,
            self.max_pending,
        );
        drop(state);

        match outcome {
            NoteOutcome::WakeWorker => self.wake.notify_one(),
            NoteOutcome::PendingCapacityReached => tracing::warn!(
                max_pending = self.max_pending,
                "Automatic chat-history queue is full; skipping a new locator"
            ),
            NoteOutcome::NoWake => {}
        }
    }

    /// Explicit history snapshots stay immediate and observable, but share the
    /// execution gate and global rate boundary with automatic snapshots.
    pub async fn backup_character_explicit(
        &self,
        character_id: &str,
        file_name: &str,
    ) -> Result<(), ApplicationError> {
        validate_character_path_component(character_id)?;
        validate_chat_file_name(file_name, "Chat file name")?;

        let locator = ChatHistoryLocator::Character {
            character_id: character_id.to_string(),
            file_name: file_name.to_string(),
        };
        let _execution_guard = self.execution_gate.lock().await;
        let committed_before = self.state.lock().await.next_commit_seq;

        self.chat_repository
            .backup_chat(character_id, file_name)
            .await?;

        let mut state = self.state.lock().await;
        state.complete_explicit(
            &locator,
            committed_before,
            Instant::now(),
            self.minimum_interval,
        );
        drop(state);
        self.wake.notify_one();
        Ok(())
    }

    pub async fn invalidate(&self, locator: &ChatHistoryLocator) {
        let mut state = self.state.lock().await;
        state.invalidate(locator);
        drop(state);
        self.wake.notify_one();
    }

    pub async fn invalidate_character(&self, character_id: &str) {
        let mut state = self.state.lock().await;
        state.invalidate_character(character_id);
        drop(state);
        self.wake.notify_one();
    }

    pub async fn invalidate_all_pending(&self) {
        let mut state = self.state.lock().await;
        state.invalidate_all_pending();
        drop(state);
        self.wake.notify_one();
    }

    #[cfg(any(test, feature = "test-support"))]
    pub async fn commit_sequence_for_test(&self) -> u64 {
        self.state.lock().await.next_commit_seq
    }

    pub async fn lock_snapshot_execution(&self) -> MutexGuard<'_, ()> {
        self.execution_gate.lock().await
    }

    pub async fn run(self: Arc<Self>, cancel: CancellationToken) {
        loop {
            let notified = self.wake.notified();
            tokio::pin!(notified);

            match self.worker_decision(Instant::now()).await {
                WorkerDecision::Stopped => {
                    tokio::select! {
                        _ = &mut notified => continue,
                        _ = cancel.cancelled() => break,
                    }
                }
                WorkerDecision::WaitUntil(deadline) => {
                    tokio::select! {
                        _ = sleep_until(deadline) => {}
                        _ = &mut notified => {}
                        _ = cancel.cancelled() => break,
                    }
                }
                WorkerDecision::Ready => {
                    let execution_guard = tokio::select! {
                        guard = self.execution_gate.lock() => guard,
                        _ = cancel.cancelled() => break,
                    };
                    if cancel.is_cancelled() {
                        break;
                    }

                    let attempt = {
                        let mut state = self.state.lock().await;
                        state.take_ready(Instant::now())
                    };
                    let Some(attempt) = attempt else {
                        drop(execution_guard);
                        continue;
                    };

                    let result = self.create_automatic_snapshot(&attempt.locator).await;
                    drop(execution_guard);

                    let mut state = self.state.lock().await;
                    match &result {
                        Err(DomainError::Transient(_)) => {
                            state.defer_automatic(&attempt, Instant::now() + self.quiet_period)
                        }
                        _ => state.complete_automatic(
                            &attempt,
                            Instant::now(),
                            self.minimum_interval,
                        ),
                    }
                    drop(state);

                    match result {
                        Ok(()) => {}
                        Err(DomainError::Transient(message)) => tracing::debug!(
                            locator = ?attempt.locator,
                            commit_seq = attempt.commit_seq,
                            reason = %message,
                            "Deferring busy automatic chat-history request"
                        ),
                        Err(DomainError::NotFound(message)) => tracing::debug!(
                            locator = ?attempt.locator,
                            commit_seq = attempt.commit_seq,
                            reason = %message,
                            "Skipping stale automatic chat-history request"
                        ),
                        Err(error) => tracing::error!(
                            target = tt_contracts::observability::USER_VISIBLE_ERROR,
                            locator = ?attempt.locator,
                            commit_seq = attempt.commit_seq,
                            error = %error,
                            "Automatic chat-history snapshot failed"
                        ),
                    }
                    self.wake.notify_one();
                }
            }
        }
    }

    async fn worker_decision(&self, now: Instant) -> WorkerDecision {
        self.state.lock().await.worker_decision(now)
    }

    async fn create_automatic_snapshot(
        &self,
        locator: &ChatHistoryLocator,
    ) -> Result<(), DomainError> {
        match locator {
            ChatHistoryLocator::Character {
                character_id,
                file_name,
            } => {
                self.chat_repository
                    .backup_chat_automatic(character_id, file_name)
                    .await
            }
            ChatHistoryLocator::Group { chat_id } => {
                self.group_chat_repository
                    .backup_group_chat_automatic(chat_id)
                    .await
            }
        }
    }
}
