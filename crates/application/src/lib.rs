//! UI-independent manager decisions shared by all native desktop shells.

use std::fmt;

use serde::{Deserialize, Serialize};
use waypoint_compatibility::{SupportDecision, UnsupportedReason};
use waypoint_domain::ProfileId;

pub const ONBOARDING_SCHEMA_VERSION: u32 = 2;
pub const OPERATION_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OnboardingStatus {
    #[default]
    NotStarted,
    InProgress,
    Skipped,
    Complete,
}

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OnboardingStep {
    #[default]
    Welcome,
    GameSelection,
    Compatibility,
    ProfileSelection,
    Review,
    Ready,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OnboardingRecord {
    pub schema_version: u32,
    pub status: OnboardingStatus,
    pub step: OnboardingStep,
    pub selected_installation_id: Option<String>,
    pub selected_profile: Option<ProfileId>,
    pub setup_reviewed: bool,
}

impl OnboardingRecord {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn validate(&self) -> Result<(), ApplicationError> {
        if self.schema_version != ONBOARDING_SCHEMA_VERSION {
            return Err(ApplicationError::InvalidOnboarding);
        }
        if self.status == OnboardingStatus::Complete
            && (self.step != OnboardingStep::Ready || self.selected_installation_id.is_none())
        {
            return Err(ApplicationError::InvalidOnboarding);
        }
        if self
            .selected_installation_id
            .as_deref()
            .is_some_and(|id| !valid_installation_id(id))
        {
            return Err(ApplicationError::InvalidOnboarding);
        }
        Ok(())
    }

    pub fn begin_or_resume(&mut self) -> Result<OnboardingStep, ApplicationError> {
        self.validate()?;
        if self.status == OnboardingStatus::Complete {
            return Err(ApplicationError::OnboardingAlreadyComplete);
        }
        self.status = OnboardingStatus::InProgress;
        Ok(self.step)
    }

    pub fn choose_installation(
        &mut self,
        installation_id: Option<String>,
    ) -> Result<(), ApplicationError> {
        self.require_in_progress(OnboardingStep::GameSelection)?;
        if installation_id
            .as_deref()
            .is_some_and(|id| !valid_installation_id(id))
        {
            return Err(ApplicationError::InvalidOnboarding);
        }
        self.selected_installation_id = installation_id;
        self.selected_profile = None;
        self.setup_reviewed = false;
        Ok(())
    }

    pub fn choose_profile(&mut self, profile: ProfileId) -> Result<(), ApplicationError> {
        self.require_in_progress(OnboardingStep::ProfileSelection)?;
        self.selected_profile = Some(profile);
        self.setup_reviewed = false;
        Ok(())
    }

    pub fn mark_setup_reviewed(&mut self) -> Result<(), ApplicationError> {
        self.require_in_progress(OnboardingStep::Review)?;
        self.setup_reviewed = true;
        Ok(())
    }

    pub fn advance(&mut self) -> Result<OnboardingStep, ApplicationError> {
        self.validate()?;
        if self.status == OnboardingStatus::Skipped {
            self.status = OnboardingStatus::InProgress;
        }
        if self.status == OnboardingStatus::NotStarted {
            self.status = OnboardingStatus::InProgress;
        }
        self.step = match self.step {
            OnboardingStep::Welcome => OnboardingStep::GameSelection,
            OnboardingStep::GameSelection => {
                if self.selected_installation_id.is_none() {
                    return Err(ApplicationError::SelectionRequired("installation"));
                }
                OnboardingStep::Compatibility
            }
            OnboardingStep::Compatibility => OnboardingStep::ProfileSelection,
            OnboardingStep::ProfileSelection => {
                if self.selected_profile.is_none() {
                    return Err(ApplicationError::SelectionRequired("profile"));
                }
                OnboardingStep::Review
            }
            OnboardingStep::Review => {
                if !self.setup_reviewed {
                    return Err(ApplicationError::ReviewRequired);
                }
                OnboardingStep::Ready
            }
            OnboardingStep::Ready => {
                self.status = OnboardingStatus::Complete;
                return Ok(OnboardingStep::Ready);
            }
        };
        Ok(self.step)
    }

    pub fn skip_for_now(&mut self) -> Result<(), ApplicationError> {
        self.validate()?;
        if self.status == OnboardingStatus::Complete {
            return Err(ApplicationError::OnboardingAlreadyComplete);
        }
        self.status = OnboardingStatus::Skipped;
        Ok(())
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    fn require_in_progress(&self, expected: OnboardingStep) -> Result<(), ApplicationError> {
        if self.status != OnboardingStatus::InProgress || self.step != expected {
            return Err(ApplicationError::UnexpectedOnboardingAction);
        }
        Ok(())
    }
}

impl Default for OnboardingRecord {
    fn default() -> Self {
        Self {
            schema_version: ONBOARDING_SCHEMA_VERSION,
            status: OnboardingStatus::NotStarted,
            step: OnboardingStep::Welcome,
            selected_installation_id: None,
            selected_profile: None,
            setup_reviewed: false,
        }
    }
}

fn valid_installation_id(value: &str) -> bool {
    value.strip_prefix("install-").is_some_and(|suffix| {
        suffix.len() == 24
            && suffix
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LaunchRoute {
    Standard,
    Modded,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityAvailability {
    pub standard: bool,
    pub modded: bool,
    pub offline: bool,
    pub recovery: bool,
    pub modded_reasons: Vec<ModdedUnavailableReason>,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModdedUnavailableReason {
    GameNotIdentified,
    NoExactCompatibilityCell,
    EvidenceConflict,
    BuildNotVerified,
    RuntimeNotVerified,
    LoaderNotVerified,
    LaunchRouteNotVerified,
    PayloadNotVerified,
}

/// Derive user-visible capabilities from observed evidence and exact runtime
/// evidence. A generic manager never treats unknown compatibility as support.
pub fn capability_availability(
    game_identified: bool,
    standard_launch_route_known: bool,
    support: &SupportDecision,
    adapter_can_launch: bool,
    payload_ready_channel_verified: bool,
    has_pending_recovery: bool,
) -> CapabilityAvailability {
    let mut modded_reasons = Vec::new();
    if !game_identified {
        modded_reasons.push(ModdedUnavailableReason::GameNotIdentified);
    }
    match support {
        SupportDecision::Supported(_) => {}
        SupportDecision::Unsupported { reasons } => {
            for reason in reasons {
                match reason {
                    UnsupportedReason::NoExactCell => {
                        modded_reasons.push(ModdedUnavailableReason::NoExactCompatibilityCell);
                    }
                    UnsupportedReason::EvidenceConflict => {
                        modded_reasons.push(ModdedUnavailableReason::EvidenceConflict);
                    }
                    UnsupportedReason::NotRuntimeVerified(status) => {
                        use waypoint_compatibility::EvidenceStatus;
                        let mapped = match status {
                            EvidenceStatus::SourceReviewed | EvidenceStatus::BuildVerified => {
                                ModdedUnavailableReason::BuildNotVerified
                            }
                            EvidenceStatus::Unsupported => {
                                ModdedUnavailableReason::RuntimeNotVerified
                            }
                            EvidenceStatus::RuntimeVerified => {
                                ModdedUnavailableReason::PayloadNotVerified
                            }
                        };
                        modded_reasons.push(mapped);
                    }
                }
            }
        }
    }
    if !adapter_can_launch {
        modded_reasons.push(ModdedUnavailableReason::LaunchRouteNotVerified);
    }
    if !payload_ready_channel_verified {
        modded_reasons.push(ModdedUnavailableReason::PayloadNotVerified);
    }
    modded_reasons.sort();
    modded_reasons.dedup();
    CapabilityAvailability {
        standard: game_identified && standard_launch_route_known,
        modded: modded_reasons.is_empty(),
        offline: true,
        recovery: has_pending_recovery,
        modded_reasons,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LaunchState {
    Idle,
    StartingManagerRoute,
    StartingLoader,
    WaitingForPayload,
    Ready,
    Stopping,
    Exited,
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaunchLifecycle {
    route: LaunchRoute,
    state: LaunchState,
}

#[derive(Default)]
pub struct LaunchCoordinator {
    active: Option<LaunchLifecycle>,
}

impl LaunchCoordinator {
    pub fn start(
        &mut self,
        route: LaunchRoute,
        availability: &CapabilityAvailability,
    ) -> Result<(), ApplicationError> {
        if self
            .active
            .as_ref()
            .is_some_and(|launch| launch.state() != LaunchState::Exited)
        {
            return Err(ApplicationError::LaunchAlreadyActive);
        }
        self.active = Some(LaunchLifecycle::new(route, availability)?);
        self.active
            .as_mut()
            .ok_or(ApplicationError::LaunchAlreadyActive)?
            .transition(LaunchState::StartingManagerRoute)
    }

    pub fn active(&self) -> Option<&LaunchLifecycle> {
        self.active.as_ref()
    }

    pub fn active_mut(&mut self) -> Option<&mut LaunchLifecycle> {
        self.active.as_mut()
    }
}

impl LaunchLifecycle {
    pub fn new(
        route: LaunchRoute,
        available: &CapabilityAvailability,
    ) -> Result<Self, ApplicationError> {
        let is_available = match route {
            LaunchRoute::Standard => available.standard,
            LaunchRoute::Modded => available.modded,
        };
        if !is_available {
            return Err(ApplicationError::LaunchRouteUnavailable(route));
        }
        Ok(Self {
            route,
            state: LaunchState::Idle,
        })
    }

    pub fn state(&self) -> LaunchState {
        self.state
    }

    pub fn route(&self) -> LaunchRoute {
        self.route
    }

    pub fn transition(&mut self, next: LaunchState) -> Result<(), ApplicationError> {
        let allowed = matches!(
            (self.route, self.state, next),
            (_, LaunchState::Idle, LaunchState::StartingManagerRoute)
                | (
                    LaunchRoute::Standard,
                    LaunchState::StartingManagerRoute,
                    LaunchState::Ready
                )
                | (
                    LaunchRoute::Modded,
                    LaunchState::StartingManagerRoute,
                    LaunchState::StartingLoader,
                )
                | (
                    LaunchRoute::Modded,
                    LaunchState::StartingLoader,
                    LaunchState::WaitingForPayload,
                )
                | (
                    LaunchRoute::Modded,
                    LaunchState::WaitingForPayload,
                    LaunchState::Ready,
                )
                | (_, LaunchState::Ready, LaunchState::Stopping)
                | (_, LaunchState::Ready, LaunchState::Failed)
                | (_, LaunchState::Stopping, LaunchState::Exited)
                | (
                    _,
                    LaunchState::StartingManagerRoute
                        | LaunchState::StartingLoader
                        | LaunchState::WaitingForPayload,
                    LaunchState::Failed,
                )
                | (_, LaunchState::Failed, LaunchState::Exited)
        );
        if !allowed {
            return Err(ApplicationError::InvalidLaunchTransition {
                from: self.state,
                to: next,
            });
        }
        self.state = next;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperationKind {
    Discovery,
    CatalogRefresh,
    PackageReview,
    Install,
    Update,
    Uninstall,
    ProfileImport,
    ProfileExport,
    Launch,
    Recovery,
    AppUpdate,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperationStatus {
    Queued,
    Running,
    Cancelling,
    Succeeded,
    Failed,
    Cancelled,
    RecoveryRequired,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationRecord {
    pub schema_version: u32,
    pub id: String,
    pub kind: OperationKind,
    pub status: OperationStatus,
    pub progress_percent: u8,
    pub error_code: Option<String>,
}

impl OperationRecord {
    pub fn new(id: impl Into<String>, kind: OperationKind) -> Result<Self, ApplicationError> {
        let id = id.into();
        if id.is_empty() || id.len() > 80 || id.chars().any(char::is_control) {
            return Err(ApplicationError::InvalidOperationId);
        }
        Ok(Self {
            schema_version: OPERATION_SCHEMA_VERSION,
            id,
            kind,
            status: OperationStatus::Queued,
            progress_percent: 0,
            error_code: None,
        })
    }

    pub fn set_progress(&mut self, progress_percent: u8) -> Result<(), ApplicationError> {
        if self.status != OperationStatus::Running
            || progress_percent > 100
            || progress_percent < self.progress_percent
        {
            return Err(ApplicationError::InvalidOperationTransition);
        }
        self.progress_percent = progress_percent;
        Ok(())
    }

    pub fn validate(&self) -> Result<(), ApplicationError> {
        if self.schema_version != OPERATION_SCHEMA_VERSION
            || self.id.is_empty()
            || self.id.len() > 80
            || self.id.chars().any(char::is_control)
            || self.progress_percent > 100
        {
            return Err(ApplicationError::InvalidOperationId);
        }
        if matches!(
            self.status,
            OperationStatus::Failed | OperationStatus::RecoveryRequired
        ) != self.error_code.is_some()
        {
            return Err(ApplicationError::InvalidErrorCode);
        }
        if self
            .error_code
            .as_deref()
            .is_some_and(|code| !valid_error_code(code))
        {
            return Err(ApplicationError::InvalidErrorCode);
        }
        Ok(())
    }

    pub fn transition(
        &mut self,
        next: OperationStatus,
        error_code: Option<String>,
    ) -> Result<(), ApplicationError> {
        let allowed = matches!(
            (self.status, next),
            (
                OperationStatus::Queued,
                OperationStatus::Running | OperationStatus::Cancelled
            ) | (
                OperationStatus::Running,
                OperationStatus::Cancelling
                    | OperationStatus::Succeeded
                    | OperationStatus::Failed
                    | OperationStatus::RecoveryRequired
            ) | (
                OperationStatus::Cancelling,
                OperationStatus::Cancelled
                    | OperationStatus::Failed
                    | OperationStatus::RecoveryRequired
            ) | (
                OperationStatus::RecoveryRequired,
                OperationStatus::Running | OperationStatus::Failed | OperationStatus::Succeeded
            )
        );
        if !allowed {
            return Err(ApplicationError::InvalidOperationTransition);
        }
        if matches!(
            next,
            OperationStatus::Failed | OperationStatus::RecoveryRequired
        ) {
            let code = error_code.as_deref().unwrap_or_default();
            if !valid_error_code(code) {
                return Err(ApplicationError::InvalidErrorCode);
            }
            self.error_code = Some(code.to_owned());
        } else if error_code.is_some() {
            return Err(ApplicationError::InvalidErrorCode);
        } else {
            self.error_code = None;
        }
        self.status = next;
        if next == OperationStatus::Succeeded {
            self.progress_percent = 100;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ApplicationError {
    InvalidOnboarding,
    OnboardingAlreadyComplete,
    UnexpectedOnboardingAction,
    SelectionRequired(&'static str),
    ReviewRequired,
    LaunchRouteUnavailable(LaunchRoute),
    LaunchAlreadyActive,
    InvalidLaunchTransition { from: LaunchState, to: LaunchState },
    InvalidOperationId,
    InvalidOperationTransition,
    InvalidErrorCode,
}

impl fmt::Display for ApplicationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidOnboarding => formatter.write_str("onboarding state is invalid"),
            Self::OnboardingAlreadyComplete => {
                formatter.write_str("onboarding is already complete")
            }
            Self::UnexpectedOnboardingAction => {
                formatter.write_str("action does not match the onboarding step")
            }
            Self::SelectionRequired(kind) => write!(formatter, "select a {kind} to continue"),
            Self::ReviewRequired => {
                formatter.write_str("review the planned setup changes before continuing")
            }
            Self::LaunchRouteUnavailable(route) => {
                write!(formatter, "{route:?} launch is unavailable for this game")
            }
            Self::LaunchAlreadyActive => formatter.write_str("a game launch is already active"),
            Self::InvalidLaunchTransition { from, to } => write!(
                formatter,
                "invalid launch state transition: {from:?} to {to:?}"
            ),
            Self::InvalidOperationId => formatter.write_str("operation ID is invalid"),
            Self::InvalidOperationTransition => {
                formatter.write_str("operation state transition is invalid")
            }
            Self::InvalidErrorCode => formatter.write_str("operation error code is invalid"),
        }
    }
}

fn valid_error_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 64
        && code
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

impl std::error::Error for ApplicationError {}

#[cfg(test)]
mod tests {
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
}
