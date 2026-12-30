use std::cmp::max;
use std::collections::HashMap;
use std::time::Duration;

use tokio::time::Instant;

use crate::dto::chat_history_dto::{ChatHistoryLocator, CurrentCommitReason};
use crate::errors::ApplicationError;

#[derive(Debug)]
pub(super) struct CoordinatorState {
    pub(super) active_generation: Option<ActiveGeneration>,
    pub(super) pending: HashMap<ChatHistoryLocator, PendingSnapshot>,
    in_flight: Option<SnapshotAttempt>,
    pub(super) next_commit_seq: u64,
    next_order: u64,
    pub(super) next_automatic_at: Instant,
}

impl CoordinatorState {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            active_generation: None,
            pending: HashMap::new(),
            in_flight: None,
            next_commit_seq: 0,
            next_order: 0,
            next_automatic_at: now,
        }
    }

    pub(super) fn begin_generation(&mut self, locator: ChatHistoryLocator) -> bool {
        let replaced_stale_generation = self.active_generation.take().is_some();
        let suspended = self.pending.remove(&locator);
        self.active_generation = Some(ActiveGeneration {
            locator,
            suspended,
            latest_commit_seq: self.next_commit_seq,
            saw_commit: false,
            saw_checkpoint: false,
        });
        replaced_stale_generation
    }

    pub(super) fn finish_generation(
        &mut self,
        locator: &ChatHistoryLocator,
        now: Instant,
        quiet_period: Duration,
        max_pending: usize,
    ) -> Result<NoteOutcome, ApplicationError> {
        let Some(active) = self.active_generation.as_ref() else {
            return Err(ApplicationError::Conflict(
                "No outer generation is active".to_string(),
            ));
        };
        if &active.locator != locator {
            return Err(ApplicationError::Conflict(
                "Generation finish locator does not match its start locator".to_string(),
            ));
        }

        let active = self
            .active_generation
            .take()
            .expect("active generation was checked above");
        let outcome = if active.saw_checkpoint {
            self.schedule(
                active.locator,
                active.latest_commit_seq,
                now + quiet_period,
                max_pending,
            )
        } else if !active.saw_commit
            && let Some(suspended) = active.suspended
        {
            if self.pending.len() >= max_pending {
                NoteOutcome::PendingCapacityReached
            } else {
                self.pending.insert(active.locator, suspended);
                NoteOutcome::WakeWorker
            }
        } else {
            NoteOutcome::NoWake
        };
        Ok(outcome)
    }

    pub(super) fn note_commit(
        &mut self,
        locator: ChatHistoryLocator,
        reason: CurrentCommitReason,
        now: Instant,
        quiet_period: Duration,
        max_pending: usize,
    ) -> NoteOutcome {
        self.next_commit_seq += 1;
        let commit_seq = self.next_commit_seq;

        if let Some(active) = self.active_generation.as_mut()
            && active.locator == locator
        {
            active.latest_commit_seq = commit_seq;
            active.saw_commit = true;
            active.saw_checkpoint |= reason == CurrentCommitReason::GenerationCheckpoint;
            return NoteOutcome::NoWake;
        }

        match reason {
            CurrentCommitReason::ProviderBarrier => {
                self.pending.remove(&locator);
                NoteOutcome::WakeWorker
            }
            CurrentCommitReason::Mutation | CurrentCommitReason::GenerationCheckpoint => {
                self.schedule(locator, commit_seq, now + quiet_period, max_pending)
            }
            CurrentCommitReason::Maintenance => {
                if let Some(pending) = self.pending.get_mut(&locator) {
                    pending.commit_seq = commit_seq;
                }
                NoteOutcome::NoWake
            }
        }
    }

    fn schedule(
        &mut self,
        locator: ChatHistoryLocator,
        commit_seq: u64,
        due_at: Instant,
        max_pending: usize,
    ) -> NoteOutcome {
        if let Some(pending) = self.pending.get_mut(&locator) {
            pending.commit_seq = commit_seq;
            pending.due_at = due_at;
            return NoteOutcome::WakeWorker;
        }
        if self.pending.len() >= max_pending {
            return NoteOutcome::PendingCapacityReached;
        }

        let order = self.next_order;
        self.next_order += 1;
        self.pending.insert(
            locator,
            PendingSnapshot {
                commit_seq,
                due_at,
                order,
            },
        );
        NoteOutcome::WakeWorker
    }

    pub(super) fn worker_decision(&self, now: Instant) -> WorkerDecision {
        if self.active_generation.is_some() || self.pending.is_empty() {
            return WorkerDecision::Stopped;
        }

        let deadline = self
            .pending
            .values()
            .map(|pending| max(pending.due_at, self.next_automatic_at))
            .min()
            .expect("pending map is not empty");
        if deadline <= now {
            WorkerDecision::Ready
        } else {
            WorkerDecision::WaitUntil(deadline)
        }
    }

    pub(super) fn take_ready(&mut self, now: Instant) -> Option<SnapshotAttempt> {
        if self.active_generation.is_some() || self.in_flight.is_some() {
            return None;
        }

        let (locator, _) = self
            .pending
            .iter()
            .filter_map(|(locator, pending)| {
                let deadline = max(pending.due_at, self.next_automatic_at);
                (deadline <= now).then_some((locator, (deadline, pending.order)))
            })
            .min_by_key(|(_, key)| *key)?;
        let locator = locator.clone();
        let pending = self
            .pending
            .remove(&locator)
            .expect("selected pending snapshot must exist");
        let attempt = SnapshotAttempt {
            locator,
            commit_seq: pending.commit_seq,
        };
        self.in_flight = Some(attempt.clone());
        Some(attempt)
    }

    pub(super) fn complete_automatic(
        &mut self,
        attempt: &SnapshotAttempt,
        now: Instant,
        minimum_interval: Duration,
    ) {
        let current = self
            .in_flight
            .take()
            .expect("automatic completion requires an in-flight snapshot");
        assert_eq!(&current, attempt, "automatic snapshot completion mismatch");
        self.next_automatic_at = max(self.next_automatic_at, now + minimum_interval);
    }

    pub(super) fn defer_automatic(&mut self, attempt: &SnapshotAttempt, retry_at: Instant) {
        let current = self
            .in_flight
            .take()
            .expect("automatic deferral requires an in-flight snapshot");
        assert_eq!(&current, attempt, "automatic snapshot deferral mismatch");

        if self.pending.contains_key(&attempt.locator) {
            return;
        }

        // The in-flight attempt owns one reserved slot, so a deferral stays bounded
        // at max_pending + 1 even if another locator filled the pending map meanwhile.
        let order = self.next_order;
        self.next_order += 1;
        self.pending.insert(
            attempt.locator.clone(),
            PendingSnapshot {
                commit_seq: attempt.commit_seq,
                due_at: retry_at,
                order,
            },
        );
    }

    pub(super) fn complete_explicit(
        &mut self,
        locator: &ChatHistoryLocator,
        committed_before: u64,
        now: Instant,
        minimum_interval: Duration,
    ) {
        if self
            .pending
            .get(locator)
            .is_some_and(|pending| pending.commit_seq <= committed_before)
        {
            self.pending.remove(locator);
        }
        if let Some(active) = self.active_generation.as_mut()
            && &active.locator == locator
            && active
                .suspended
                .as_ref()
                .is_some_and(|pending| pending.commit_seq <= committed_before)
        {
            active.suspended = None;
        }
        self.next_automatic_at = max(self.next_automatic_at, now + minimum_interval);
    }

    pub(super) fn invalidate(&mut self, locator: &ChatHistoryLocator) {
        self.pending.remove(locator);
        if let Some(active) = self.active_generation.as_mut()
            && &active.locator == locator
        {
            active.suspended = None;
            active.saw_checkpoint = false;
        }
    }

    pub(super) fn invalidate_character(&mut self, character_id: &str) {
        self.pending.retain(|locator, _| {
            !matches!(
                locator,
                ChatHistoryLocator::Character {
                    character_id: pending_character_id,
                    ..
                } if pending_character_id == character_id
            )
        });
        if let Some(active) = self.active_generation.as_mut()
            && matches!(
                &active.locator,
                ChatHistoryLocator::Character {
                    character_id: active_character_id,
                    ..
                } if active_character_id == character_id
            )
        {
            active.suspended = None;
            active.saw_checkpoint = false;
        }
    }

    pub(super) fn invalidate_all_pending(&mut self) {
        self.pending.clear();
        if let Some(active) = self.active_generation.as_mut() {
            active.suspended = None;
            active.saw_checkpoint = false;
        }
    }
}

#[derive(Debug)]
pub(super) struct ActiveGeneration {
    pub(super) locator: ChatHistoryLocator,
    suspended: Option<PendingSnapshot>,
    latest_commit_seq: u64,
    saw_commit: bool,
    saw_checkpoint: bool,
}

#[derive(Clone, Debug)]
pub(super) struct PendingSnapshot {
    pub(super) commit_seq: u64,
    pub(super) due_at: Instant,
    order: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct SnapshotAttempt {
    pub(super) locator: ChatHistoryLocator,
    pub(super) commit_seq: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum NoteOutcome {
    WakeWorker,
    NoWake,
    PendingCapacityReached,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum WorkerDecision {
    Stopped,
    WaitUntil(Instant),
    Ready,
}
