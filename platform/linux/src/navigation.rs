use super::*;

pub(super) fn register_navigation_actions(
    application: &adw::Application,
    window: &ApplicationWindow,
    stack: &ViewStack,
    split_view: &NavigationSplitView,
    navigation_enabled: &Rc<Cell<bool>>,
    open_diagnostics: &OpenDiagnosticsAction,
) {
    for (action_name, page_name) in NAVIGATION_SHORTCUT_ACTIONS {
        let action = gtk::gio::SimpleAction::new(action_name, None);
        let stack = stack.clone();
        let split_view = split_view.clone();
        let navigation_enabled = Rc::clone(navigation_enabled);
        let open_diagnostics = open_diagnostics.clone();
        action.connect_activate(move |_, _| {
            if !navigation_enabled.get() {
                return;
            }
            stack.set_visible_child_name(page_name);
            split_view.set_show_content(true);
            if action_name == "open-activity" {
                open_diagnostics.trigger();
            }
        });
        window.add_action(&action);
        application.set_accels_for_action(&format!("win.{action_name}"), &[]);
    }
}

pub(super) fn update_navigation_accelerators(application: &adw::Application, settings: &Value) {
    let shortcuts = settings.get("shortcuts").and_then(Value::as_object);
    for (action_name, _) in NAVIGATION_SHORTCUT_ACTIONS {
        let accelerators = shortcuts
            .and_then(|shortcuts| shortcuts.get(action_name))
            .and_then(gtk_accelerator)
            .into_iter()
            .collect::<Vec<_>>();
        let references = accelerators.iter().map(String::as_str).collect::<Vec<_>>();
        application.set_accels_for_action(&format!("win.{action_name}"), &references);
    }
}

fn gtk_accelerator(value: &Value) -> Option<String> {
    let key = value.get("key")?.as_str()?;
    if key.len() != 1 || !key.as_bytes()[0].is_ascii_alphanumeric() {
        return None;
    }
    let modifiers = value.get("modifiers")?.as_array()?;
    let mut accelerator = String::new();
    for modifier in modifiers.iter().filter_map(Value::as_str) {
        accelerator.push_str(match modifier {
            "control" => "<Control>",
            "alt" => "<Alt>",
            "shift" => "<Shift>",
            "super" => "<Super>",
            _ => return None,
        });
    }
    accelerator.push_str(key);
    Some(accelerator)
}

pub(super) fn navigation_shortcut_title(action: &str) -> String {
    match action {
        "open-library" => gettext("Library"),
        "open-profiles" => gettext("Presets"),
        "open-mods" => gettext("Mods"),
        "open-configuration" => gettext("Configuration"),
        "open-activity" => gettext("Diagnostics & recovery"),
        "open-settings" => gettext("Settings"),
        _ => action.to_owned(),
    }
}

pub(super) fn shortcut_conflict(shortcuts: &Value) -> Option<(String, String)> {
    let shortcuts = shortcuts.as_object()?;
    let mut assigned = BTreeMap::<String, String>::new();
    for (action, shortcut) in shortcuts {
        let key = shortcut.get("key")?.as_str()?.to_ascii_lowercase();
        let mut modifiers = shortcut
            .get("modifiers")?
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        modifiers.sort_unstable();
        let signature = format!("{}:{key}", modifiers.join("+"));
        if let Some(previous) = assigned.insert(signature, action.clone()) {
            return Some((previous, action.clone()));
        }
    }
    None
}

pub(super) fn shortcut_choice_index(shortcuts: &Value, action: &str) -> u32 {
    shortcuts
        .get(action)
        .and_then(|shortcut| shortcut.get("key"))
        .and_then(Value::as_str)
        .and_then(|key| key.parse::<u32>().ok())
        .filter(|key| (1..=9).contains(key))
        .unwrap_or(0)
}

pub(super) fn shortcut_key(index: u32) -> Option<&'static str> {
    match index {
        1 => Some("1"),
        2 => Some("2"),
        3 => Some("3"),
        4 => Some("4"),
        5 => Some("5"),
        6 => Some("6"),
        7 => Some("7"),
        8 => Some("8"),
        9 => Some("9"),
        _ => None,
    }
}

pub(super) fn navigation_shortcuts_with_choices(
    settings: &Value,
    choices: &[(String, DropDown)],
    modifiers: &BTreeMap<String, Vec<String>>,
) -> Value {
    let mut shortcuts = settings
        .get("shortcuts")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    for (action, dropdown) in choices {
        let key = shortcut_key(dropdown.selected());
        if let Some(key) = key {
            let mut shortcut = shortcuts
                .get(action)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            if let Some(action_modifiers) = modifiers.get(action) {
                shortcut.insert(
                    "modifiers".to_owned(),
                    Value::Array(
                        action_modifiers
                            .iter()
                            .cloned()
                            .map(Value::String)
                            .collect(),
                    ),
                );
            } else if !shortcut.contains_key("modifiers") {
                shortcut.insert("modifiers".to_owned(), json!(["control", "shift"]));
            }
            shortcut.insert("key".to_owned(), Value::String(key.to_owned()));
            shortcuts.insert(action.to_string(), Value::Object(shortcut));
        } else {
            shortcuts.remove(action);
        }
    }
    Value::Object(shortcuts)
}

pub(super) fn shortcut_hint(modifiers: &[String], key: &str) -> String {
    if key.is_empty() {
        return gettext("Off");
    }
    let labels = modifiers
        .iter()
        .map(|modifier| match modifier.as_str() {
            "control" => gettext("Ctrl"),
            "alt" => gettext("Alt"),
            "shift" => gettext("Shift"),
            "super" => gettext("Super"),
            _ => modifier.clone(),
        })
        .collect::<Vec<_>>();
    let key = key.to_ascii_uppercase();
    if labels.is_empty() {
        key
    } else {
        format!("{}+{key}", labels.join("+"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_hint_joins_modifiers_and_key() {
        assert_eq!(
            shortcut_hint(&["control".to_owned(), "shift".to_owned()], "1"),
            "Ctrl+Shift+1"
        );
        assert_eq!(shortcut_hint(&[], "a"), "A");
        assert_eq!(shortcut_hint(&["control".to_owned()], ""), "Off");
    }

    #[test]
    fn native_navigation_opens_every_destination() {
        adw::init().expect("GTK display");
        let application = adw::Application::builder()
            .application_id("com.waypoint.NavigationTest")
            .build();
        application
            .register(None::<&gtk::gio::Cancellable>)
            .unwrap();
        let (window, stack) = build_window(&application);
        assert_eq!(stack.visible_child_name().as_deref(), Some("library"));
        assert!(stack.child_by_name("activity").is_none());
        for (action, page) in NAVIGATION_SHORTCUT_ACTIONS.iter().rev().copied() {
            window
                .lookup_action(action)
                .expect("registered navigation action")
                .activate(None);
            assert_eq!(
                stack.visible_child_name().as_deref(),
                Some(page),
                "{action}"
            );
        }
        window.close();
        crate::profiles::page::assert_profiles_filter_hides_non_matching_wrap_box_rows();
    }
}
