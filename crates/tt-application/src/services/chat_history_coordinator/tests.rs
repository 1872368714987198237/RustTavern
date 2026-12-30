use super::*;

fn character(file_name: &str) -> ChatHistoryLocator {
    ChatHistoryLocator::Character {
        character_id: "alice".to_string(),
        file_name: file_name.to_string(),
    }
}

#[test]
fn provider_only_generation_does_not_schedule_history() {
    let now = Instant::now();
    let locator = character("chat");
    let mut state = CoordinatorState::new(now);

    state.begin_generation(locator.clone());
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::ProviderBarrier,
        now,
        Duration::from_secs(2),
        32,
    );
    state
        .finish_generation(&locator, now, Duration::from_secs(2), 32)
        .unwrap();

    assert!(state.pending.is_empty());
}

#[test]
fn checkpoint_and_outer_finish_schedule_the_latest_commit() {
    let now = Instant::now();
    let locator = character("chat");
    let mut state = CoordinatorState::new(now);

    state.begin_generation(locator.clone());
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::GenerationCheckpoint,
        now,
        Duration::from_secs(2),
        32,
    );
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::Mutation,
        now,
        Duration::from_secs(2),
        32,
    );
    state
        .finish_generation(&locator, now, Duration::from_secs(2), 32)
        .unwrap();

    let pending = state.pending.get(&locator).unwrap();
    assert_eq!(pending.commit_seq, 2);
    assert_eq!(pending.due_at, now + Duration::from_secs(2));
}

#[test]
fn generation_without_a_commit_restores_existing_pending_request() {
    let now = Instant::now();
    let locator = character("chat");
    let mut state = CoordinatorState::new(now);
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::Mutation,
        now,
        Duration::from_secs(2),
        32,
    );
    let expected_due = state.pending[&locator].due_at;

    state.begin_generation(locator.clone());
    state
        .finish_generation(&locator, now, Duration::from_secs(2), 32)
        .unwrap();

    assert_eq!(state.pending[&locator].due_at, expected_due);
}

#[test]
fn non_checkpoint_commit_invalidates_pre_generation_pending() {
    let now = Instant::now();
    let locator = character("chat");
    let mut state = CoordinatorState::new(now);
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::Mutation,
        now,
        Duration::ZERO,
        32,
    );

    state.begin_generation(locator.clone());
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::ProviderBarrier,
        now,
        Duration::ZERO,
        32,
    );
    state
        .finish_generation(&locator, now, Duration::ZERO, 32)
        .unwrap();

    assert!(state.pending.is_empty());
}

#[test]
fn active_generation_globally_stops_worker_admission() {
    let now = Instant::now();
    let mut state = CoordinatorState::new(now);
    state.note_commit(
        character("waiting"),
        CurrentCommitReason::Mutation,
        now,
        Duration::ZERO,
        32,
    );
    state.begin_generation(character("active"));

    assert_eq!(state.worker_decision(now), WorkerDecision::Stopped);
    assert!(state.take_ready(now).is_none());
}

#[test]
fn unrelated_commit_waits_without_being_lost_during_generation() {
    let now = Instant::now();
    let active = character("active");
    let waiting = character("waiting");
    let mut state = CoordinatorState::new(now);
    state.begin_generation(active.clone());

    state.note_commit(
        waiting.clone(),
        CurrentCommitReason::Mutation,
        now,
        Duration::ZERO,
        32,
    );

    assert!(state.pending.contains_key(&waiting));
    assert_eq!(state.worker_decision(now), WorkerDecision::Stopped);
    state
        .finish_generation(&active, now, Duration::ZERO, 32)
        .unwrap();
    assert_eq!(state.worker_decision(now), WorkerDecision::Ready);
}

#[test]
fn new_generation_replaces_stale_generation_state() {
    let now = Instant::now();
    let stale = character("stale");
    let current = character("current");
    let mut state = CoordinatorState::new(now);
    assert!(!state.begin_generation(stale));

    assert!(state.begin_generation(current.clone()));
    state.note_commit(
        current.clone(),
        CurrentCommitReason::GenerationCheckpoint,
        now,
        Duration::ZERO,
        32,
    );
    state
        .finish_generation(&current, now, Duration::ZERO, 32)
        .unwrap();

    assert!(state.pending.contains_key(&current));
}

#[test]
fn maintenance_only_refreshes_an_existing_pending_request() {
    let now = Instant::now();
    let locator = character("chat");
    let mut state = CoordinatorState::new(now);

    state.note_commit(
        locator.clone(),
        CurrentCommitReason::Maintenance,
        now,
        Duration::from_secs(30),
        32,
    );
    assert!(state.pending.is_empty());

    state.note_commit(
        locator.clone(),
        CurrentCommitReason::Mutation,
        now,
        Duration::from_secs(10),
        32,
    );
    let due_at = state.pending[&locator].due_at;
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::Maintenance,
        now + Duration::from_secs(1),
        Duration::from_secs(30),
        32,
    );

    assert_eq!(state.pending[&locator].commit_seq, 3);
    assert_eq!(state.pending[&locator].due_at, due_at);
}

#[test]
fn repeated_commits_are_latest_wins_without_growing_the_map() {
    let now = Instant::now();
    let locator = character("chat");
    let mut state = CoordinatorState::new(now);
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::Mutation,
        now,
        Duration::ZERO,
        32,
    );
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::Mutation,
        now + Duration::from_secs(1),
        Duration::ZERO,
        32,
    );

    assert_eq!(state.pending.len(), 1);
    assert_eq!(state.pending[&locator].commit_seq, 2);
}

#[test]
fn global_interval_applies_after_an_attempt_even_with_trailing_work() {
    let now = Instant::now();
    let first = character("first");
    let second = character("second");
    let mut state = CoordinatorState::new(now);
    state.note_commit(
        first,
        CurrentCommitReason::Mutation,
        now,
        Duration::ZERO,
        32,
    );
    state.note_commit(
        second,
        CurrentCommitReason::Mutation,
        now,
        Duration::ZERO,
        32,
    );

    let attempt = state.take_ready(now).unwrap();
    state.complete_automatic(&attempt, now, Duration::from_secs(60));

    assert_eq!(
        state.worker_decision(now),
        WorkerDecision::WaitUntil(now + Duration::from_secs(60))
    );
}

#[test]
fn explicit_completion_preserves_a_newer_commit() {
    let now = Instant::now();
    let locator = character("chat");
    let mut state = CoordinatorState::new(now);
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::Mutation,
        now,
        Duration::ZERO,
        32,
    );
    let explicit_started_at = state.next_commit_seq;
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::Mutation,
        now,
        Duration::ZERO,
        32,
    );

    state.complete_explicit(&locator, explicit_started_at, now, Duration::from_secs(60));

    assert_eq!(state.pending[&locator].commit_seq, 2);
}

#[test]
fn explicit_completion_clears_an_older_suspended_request() {
    let now = Instant::now();
    let locator = character("chat");
    let mut state = CoordinatorState::new(now);
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::Mutation,
        now,
        Duration::ZERO,
        32,
    );
    let explicit_started_at = state.next_commit_seq;
    state.begin_generation(locator.clone());

    state.complete_explicit(&locator, explicit_started_at, now, Duration::from_secs(60));
    state
        .finish_generation(&locator, now, Duration::ZERO, 32)
        .unwrap();

    assert!(state.pending.is_empty());
}

#[test]
fn in_flight_commit_creates_a_trailing_latest_request() {
    let now = Instant::now();
    let locator = character("chat");
    let mut state = CoordinatorState::new(now);
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::Mutation,
        now,
        Duration::ZERO,
        32,
    );
    let attempt = state.take_ready(now).unwrap();

    state.note_commit(
        locator.clone(),
        CurrentCommitReason::Mutation,
        now,
        Duration::ZERO,
        32,
    );
    state.complete_automatic(&attempt, now, Duration::from_secs(60));

    assert_eq!(state.pending[&locator].commit_seq, 2);
}

#[test]
fn transient_attempt_is_deferred_without_consuming_the_global_interval() {
    let now = Instant::now();
    let locator = character("chat");
    let mut state = CoordinatorState::new(now);
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::Mutation,
        now,
        Duration::ZERO,
        32,
    );
    let attempt = state.take_ready(now).unwrap();

    state.defer_automatic(&attempt, now + Duration::from_secs(2));

    assert_eq!(state.pending[&locator].commit_seq, attempt.commit_seq);
    assert_eq!(
        state.worker_decision(now),
        WorkerDecision::WaitUntil(now + Duration::from_secs(2))
    );
    assert_eq!(state.next_automatic_at, now);
}

#[test]
fn transient_attempt_does_not_overwrite_a_newer_trailing_request() {
    let now = Instant::now();
    let locator = character("chat");
    let mut state = CoordinatorState::new(now);
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::Mutation,
        now,
        Duration::ZERO,
        32,
    );
    let attempt = state.take_ready(now).unwrap();
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::Mutation,
        now,
        Duration::ZERO,
        32,
    );

    state.defer_automatic(&attempt, now + Duration::from_secs(2));

    assert_eq!(state.pending[&locator].commit_seq, 2);
    assert_eq!(state.pending[&locator].due_at, now);
}

#[test]
fn pending_capacity_still_allows_existing_locator_coalescing() {
    let now = Instant::now();
    let first = character("first");
    let second = character("second");
    let mut state = CoordinatorState::new(now);

    assert_eq!(
        state.note_commit(
            first.clone(),
            CurrentCommitReason::Mutation,
            now,
            Duration::ZERO,
            1,
        ),
        NoteOutcome::WakeWorker
    );
    assert_eq!(
        state.note_commit(
            second,
            CurrentCommitReason::Mutation,
            now,
            Duration::ZERO,
            1,
        ),
        NoteOutcome::PendingCapacityReached
    );
    assert_eq!(
        state.note_commit(
            first.clone(),
            CurrentCommitReason::Mutation,
            now,
            Duration::ZERO,
            1,
        ),
        NoteOutcome::WakeWorker
    );
    assert_eq!(state.pending.len(), 1);
    assert_eq!(state.pending[&first].commit_seq, 3);
}

#[test]
fn invalidate_all_preserves_generation_gate_and_global_cooldown() {
    let now = Instant::now();
    let active = character("active");
    let waiting = character("waiting");
    let mut state = CoordinatorState::new(now);
    state.next_automatic_at = now + Duration::from_secs(60);
    state.note_commit(
        waiting,
        CurrentCommitReason::Mutation,
        now,
        Duration::ZERO,
        32,
    );
    state.begin_generation(active.clone());

    state.invalidate_all_pending();

    assert!(state.pending.is_empty());
    assert_eq!(state.next_automatic_at, now + Duration::from_secs(60));
    assert_eq!(state.active_generation.as_ref().unwrap().locator, active);
}

#[test]
fn invalidation_revokes_an_active_checkpoint() {
    let now = Instant::now();
    let locator = character("active");
    let mut state = CoordinatorState::new(now);
    state.begin_generation(locator.clone());
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::GenerationCheckpoint,
        now,
        Duration::ZERO,
        32,
    );

    state.invalidate(&locator);
    state
        .finish_generation(&locator, now, Duration::ZERO, 32)
        .unwrap();

    assert!(state.pending.is_empty());
}

#[test]
fn a_new_checkpoint_after_invalidation_authorizes_history_again() {
    let now = Instant::now();
    let locator = character("active");
    let mut state = CoordinatorState::new(now);
    state.begin_generation(locator.clone());
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::GenerationCheckpoint,
        now,
        Duration::ZERO,
        32,
    );
    state.invalidate(&locator);

    state.note_commit(
        locator.clone(),
        CurrentCommitReason::GenerationCheckpoint,
        now,
        Duration::ZERO,
        32,
    );
    state
        .finish_generation(&locator, now, Duration::ZERO, 32)
        .unwrap();

    assert_eq!(state.pending[&locator].commit_seq, 2);
}

#[test]
fn completed_generation_reports_a_full_pending_map() {
    let now = Instant::now();
    let locator = character("active");
    let mut state = CoordinatorState::new(now);
    state.note_commit(
        character("waiting"),
        CurrentCommitReason::Mutation,
        now,
        Duration::ZERO,
        1,
    );
    state.begin_generation(locator.clone());
    state.note_commit(
        locator.clone(),
        CurrentCommitReason::GenerationCheckpoint,
        now,
        Duration::ZERO,
        1,
    );

    assert_eq!(
        state
            .finish_generation(&locator, now, Duration::ZERO, 1)
            .unwrap(),
        NoteOutcome::PendingCapacityReached,
    );
}
