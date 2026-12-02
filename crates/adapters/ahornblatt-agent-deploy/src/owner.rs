//! The owner of an agent (ADR-0128 addendum H12): the annotation `ahornblatt.io/owner` on the agent's
//! namespace names the project that deploys it, `<normalized repository>#<harness path>`. `agent
//! add`, `agent deploy` and the studio's Deploy decide with [`check_owner`] before they write.

use serde_json::{Value, json};

/// The annotation on the agent's namespace.
pub const OWNER_ANNOTATION: &str = "ahornblatt.io/owner";

/// `<repository>#<harness path>`: the repository as `ahornblatt_git::normalized_repository` writes it
/// (`github.com/owner/name`), the path of the harness file relative to the workspace root, `/`-separated.
pub fn owner_value(repository: &str, harness_path: &str) -> String {
    format!("{repository}#{harness_path}")
}

/// The owner a namespace object carries.
pub fn owner_of(namespace: &Value) -> Option<String> {
    namespace["metadata"]["annotations"][OWNER_ANNOTATION]
        .as_str()
        .map(str::to_owned)
}

/// A merge patch that sets the owner of an existing namespace.
pub fn owner_patch(owner: &str) -> Value {
    json!({"metadata": {"annotations": {OWNER_ANNOTATION: owner}}})
}

/// What a caller has to do about the owner once [`check_owner`] allowed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnerAction {
    /// Nothing to write: the namespace has the caller's owner, or neither has one.
    Keep,
    /// The namespace has no owner yet: mark it.
    Set(String),
    /// The caller took the agent over (`--adopt`): replace `from` by `to`.
    Replace { from: String, to: String },
}

impl OwnerAction {
    /// The owner the namespace has afterwards, given the one it has now.
    pub fn resulting(&self, current: Option<&str>) -> Option<String> {
        match self {
            Self::Keep => current.map(str::to_owned),
            Self::Set(owner) | Self::Replace { to: owner, .. } => Some(owner.clone()),
        }
    }
}

/// The namespace belongs to somebody else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedElsewhere {
    /// The owner the namespace names.
    pub current: String,
    /// The caller's owner; `None` if it has none (no project repository).
    pub caller: Option<String>,
}

impl OwnedElsewhere {
    /// A caller that has an owner can take the agent over.
    pub fn adoptable(&self) -> bool {
        self.caller.is_some()
    }

    /// The refusal of the command line tool.
    pub fn message(&self, agent: &str, namespace: &str) -> String {
        let hint = match &self.caller {
            Some(caller) => format!(
                "this is {caller}: pass --adopt to take agent {agent} over (its identity, secrets and callers stay)"
            ),
            None => format!(
                "this caller has no owner (no project repository): deploy from a harness in a project with one, or give --owner <value> to `agent add` and --adopt to take agent {agent} over"
            ),
        };
        format!(
            "agent {agent} belongs to {} (annotation {OWNER_ANNOTATION} on namespace {namespace}); {hint}",
            self.current
        )
    }
}

/// Whether a caller with owner `caller` may write to an agent whose namespace names `current`:
/// a namespace without an owner is marked (if the caller has one), the same owner is fine, another
/// owner – or a caller without one on a marked namespace – is refused unless `adopt` replaces it
/// (which needs an owner to replace it with). Pure; nothing has been written yet.
pub fn check_owner(
    current: Option<&str>,
    caller: Option<&str>,
    adopt: bool,
) -> Result<OwnerAction, OwnedElsewhere> {
    match (current, caller) {
        (None, None) => Ok(OwnerAction::Keep),
        (None, Some(caller)) => Ok(OwnerAction::Set(caller.to_owned())),
        (Some(current), Some(caller)) if current == caller => Ok(OwnerAction::Keep),
        (Some(current), Some(caller)) if adopt => Ok(OwnerAction::Replace {
            from: current.to_owned(),
            to: caller.to_owned(),
        }),
        (Some(current), caller) => Err(OwnedElsewhere {
            current: current.to_owned(),
            caller: caller.map(str::to_owned),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "github.com/acme/agents#harnesses/bot.harness.json";
    const B: &str = "github.com/other/agents#harnesses/bot.harness.json";

    #[test]
    fn the_owner_is_the_repository_and_the_harness_path() {
        assert_eq!(
            owner_value("github.com/acme/agents", "harnesses/bot.harness.json"),
            A
        );
    }

    #[test]
    fn an_unmarked_namespace_is_marked_by_a_caller_with_an_owner_and_left_alone_otherwise() {
        assert_eq!(
            check_owner(None, Some(A), false),
            Ok(OwnerAction::Set(A.into()))
        );
        assert_eq!(check_owner(None, None, false), Ok(OwnerAction::Keep));
    }

    #[test]
    fn the_same_owner_is_fine() {
        assert_eq!(check_owner(Some(A), Some(A), false), Ok(OwnerAction::Keep));
        assert_eq!(check_owner(Some(A), Some(A), true), Ok(OwnerAction::Keep));
    }

    #[test]
    fn another_owner_is_refused_and_named_unless_adopted() {
        let refused = check_owner(Some(A), Some(B), false).unwrap_err();
        assert_eq!(refused.current, A);
        assert!(refused.adoptable());
        let message = refused.message("bot", "bot");
        assert!(
            message.contains(A) && message.contains("--adopt"),
            "{message}"
        );

        assert_eq!(
            check_owner(Some(A), Some(B), true),
            Ok(OwnerAction::Replace {
                from: A.into(),
                to: B.into()
            })
        );
    }

    #[test]
    fn a_caller_without_an_owner_never_gets_a_marked_namespace_not_even_with_adopt() {
        for adopt in [false, true] {
            let refused = check_owner(Some(A), None, adopt).unwrap_err();
            assert_eq!(refused.current, A);
            assert!(!refused.adoptable());
            assert!(refused.message("bot", "bot").contains("no owner"));
        }
    }

    #[test]
    fn the_owner_after_an_action_and_the_annotation_of_a_namespace() {
        assert_eq!(OwnerAction::Keep.resulting(Some(A)), Some(A.into()));
        assert_eq!(OwnerAction::Keep.resulting(None), None);
        assert_eq!(OwnerAction::Set(B.into()).resulting(None), Some(B.into()));
        let namespace = json!({"metadata": {"annotations": {OWNER_ANNOTATION: A}}});
        assert_eq!(owner_of(&namespace).as_deref(), Some(A));
        assert_eq!(owner_of(&json!({"metadata": {}})), None);
        assert_eq!(
            owner_patch(A)["metadata"]["annotations"][OWNER_ANNOTATION],
            A
        );
    }
}
