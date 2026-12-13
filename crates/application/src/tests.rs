use super::*;

fn profile_id() -> ProfileId {
    ProfileId::new("default").expect("valid profile ID")
}

fn installation_id() -> String {
    "install-0123456789abcdef01234567".to_owned()
}

#[test]
fn onboarding_can_skip_resume_complete_and_reset_without_deleting_profile_ids() {
    let mut onboarding = OnboardingRecord::new();
    onboarding.skip_for_now().expect("skip onboarding");
    assert_eq!(onboarding.status, OnboardingStatus::Skipped);
    assert_eq!(
        onboarding.begin_or_resume().expect("resume onboarding"),
        OnboardingStep::Welcome
    );
    onboarding.advance().expect("welcome to game selection");
    onboarding
        .choose_installation(Some(installation_id()))
        .expect("choose installation");
    onboarding.advance().expect("verify screen");
    onboarding.advance().expect("profile screen");
    onboarding
        .choose_profile(profile_id())
        .expect("choose profile");
    onboarding.advance().expect("review screen");
    onboarding.mark_setup_reviewed().expect("review setup");
    onboarding.advance().expect("ready screen");
    onboarding.advance().expect("complete onboarding");
    assert_eq!(onboarding.status, OnboardingStatus::Complete);
    onboarding.reset();
    assert_eq!(onboarding.status, OnboardingStatus::NotStarted);
    assert_eq!(onboarding.selected_profile, None);
}

#[test]
fn onboarding_blocks_progress_until_required_selection_and_review() {
    let mut onboarding = OnboardingRecord::new();
    onboarding.advance().expect("start onboarding");
    assert_eq!(
        onboarding.advance(),
        Err(ApplicationError::SelectionRequired("installation"))
    );
    onboarding
        .choose_installation(Some(installation_id()))
        .expect("select installation");
    onboarding.advance().expect("show compatibility");
    onboarding.advance().expect("show profiles");
    assert_eq!(
        onboarding.advance(),
        Err(ApplicationError::SelectionRequired("profile"))
    );
    onboarding
        .choose_profile(profile_id())
        .expect("select profile");
    onboarding.advance().expect("show review");
    assert_eq!(onboarding.advance(), Err(ApplicationError::ReviewRequired));
}

#[test]
fn onboarding_rejects_malformed_installation_ids() {
    let mut onboarding = OnboardingRecord::new();
    onboarding
        .advance()
        .expect("welcome to installation selection");
    assert_eq!(
        onboarding.choose_installation(Some("steam-12345".to_owned())),
        Err(ApplicationError::InvalidOnboarding)
    );
    onboarding
        .choose_installation(Some(installation_id()))
        .expect("select a valid registry ID");
    onboarding.validate().expect("valid selected installation");
}

#[test]
fn launch_lifecycle_rejects_early_success_and_tracks_payload_readiness() {
    let available = CapabilityAvailability {
        standard: true,
        modded: true,
        offline: true,
        recovery: false,
        modded_reasons: Vec::new(),
    };
    let mut launch =
        LaunchLifecycle::new(LaunchRoute::Modded, &available).expect("create modded launch");
    assert!(launch.transition(LaunchState::Ready).is_err());
    launch
        .transition(LaunchState::StartingManagerRoute)
        .expect("launch route");
    launch
        .transition(LaunchState::StartingLoader)
        .expect("start loader");
    launch
        .transition(LaunchState::WaitingForPayload)
        .expect("wait for payload");
    launch
        .transition(LaunchState::Ready)
        .expect("payload ready");
    launch.transition(LaunchState::Stopping).expect("shutdown");
    launch
        .transition(LaunchState::Exited)
        .expect("process exited");
}

#[test]
fn launch_coordinator_blocks_duplicate_launches_until_exit() {
    let available = CapabilityAvailability {
        standard: true,
        modded: false,
        offline: true,
        recovery: false,
        modded_reasons: vec![ModdedUnavailableReason::NoExactCompatibilityCell],
    };
    let mut coordinator = LaunchCoordinator::default();
    coordinator
        .start(LaunchRoute::Standard, &available)
        .expect("start first launch");
    assert_eq!(
        coordinator.start(LaunchRoute::Standard, &available),
        Err(ApplicationError::LaunchAlreadyActive)
    );
    coordinator
        .active_mut()
        .expect("active launch")
        .transition(LaunchState::Ready)
        .expect("game started");
    coordinator
        .active_mut()
        .expect("active launch")
        .transition(LaunchState::Stopping)
        .expect("game shutdown");
    coordinator
        .active_mut()
        .expect("active launch")
        .transition(LaunchState::Exited)
        .expect("game exited");
    coordinator
        .start(LaunchRoute::Standard, &available)
        .expect("start after exit");
}

#[test]
fn operations_require_valid_transitions_and_stable_error_codes() {
    let mut operation =
        OperationRecord::new("op-1", OperationKind::Install).expect("new operation");
    operation
        .transition(OperationStatus::Running, None)
        .expect("start operation");
    operation.set_progress(45).expect("update progress");
    assert!(operation.set_progress(20).is_err());
    operation
        .transition(
            OperationStatus::RecoveryRequired,
            Some("rollback_incomplete".to_owned()),
        )
        .expect("mark recovery state");
    assert_eq!(operation.error_code.as_deref(), Some("rollback_incomplete"));
    assert!(
        operation
            .transition(OperationStatus::Succeeded, None)
            .is_ok()
    );
    assert_eq!(operation.progress_percent, 100);
}

#[test]
fn unknown_support_never_enables_modded_launch() {
    let decision = SupportDecision::Unsupported {
        reasons: vec![UnsupportedReason::NoExactCell],
    };
    let availability = capability_availability(true, true, &decision, true, true, false);
    assert!(availability.standard);
    assert!(!availability.modded);
    assert!(availability.offline);
    assert!(
        availability
            .modded_reasons
            .contains(&ModdedUnavailableReason::NoExactCompatibilityCell)
    );
}
