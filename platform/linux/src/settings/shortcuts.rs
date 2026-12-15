use super::*;

#[derive(Clone)]
pub(super) struct ShortcutsControls {
    pub(super) group: adw::PreferencesGroup,
    pub(super) controls: Vec<(String, DropDown)>,
    pub(super) hints: Vec<(String, Label)>,
    pub(super) modifiers: Rc<RefCell<BTreeMap<String, Vec<String>>>>,
    pub(super) status: Label,
    pub(super) reset_button: Button,
}

impl ShortcutsControls {
    pub(super) fn set_sensitive(&self, sensitive: bool) {
        for (_, control) in &self.controls {
            control.set_sensitive(sensitive);
        }
        self.reset_button.set_sensitive(sensitive);
    }

    pub(super) fn apply_loaded(&self, shortcuts: &Value) {
        {
            let mut modifiers_map = self.modifiers.borrow_mut();
            modifiers_map.clear();
            for (action, _) in &self.controls {
                let modifiers = shortcuts
                    .get(action)
                    .and_then(|shortcut| shortcut.get("modifiers"))
                    .and_then(Value::as_array)
                    .map(|values| {
                        values
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_else(|| vec!["control".to_owned(), "shift".to_owned()]);
                modifiers_map.insert(action.clone(), modifiers);
            }
        }
        for (action, control) in &self.controls {
            control.set_selected(shortcut_choice_index(shortcuts, action));
        }
        refresh_shortcut_hints_and_status(
            &self.controls,
            &self.hints,
            &self.modifiers.borrow(),
            &self.status,
        );
    }
}

pub(super) fn build_shortcuts_controls() -> ShortcutsControls {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Shortcuts"))
        .build();
    let expander = adw::ExpanderRow::builder()
        .title(gettext("Navigation shortcuts"))
        .subtitle(gettext("Ctrl+Shift + number for each section"))
        .build();

    let shortcut_labels = [
        gettext("Off"),
        "1".to_owned(),
        "2".to_owned(),
        "3".to_owned(),
        "4".to_owned(),
        "5".to_owned(),
        "6".to_owned(),
        "7".to_owned(),
        "8".to_owned(),
        "9".to_owned(),
    ];
    let shortcut_label_refs = shortcut_labels
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    let mut controls = Vec::with_capacity(NAVIGATION_SHORTCUT_ACTIONS.len());
    let mut hints = Vec::with_capacity(NAVIGATION_SHORTCUT_ACTIONS.len());
    let modifiers = Rc::new(RefCell::new(BTreeMap::<String, Vec<String>>::new()));
    for (action, _) in NAVIGATION_SHORTCUT_ACTIONS {
        let control = DropDown::from_strings(&shortcut_label_refs);
        control.set_valign(gtk::Align::Center);
        let title = navigation_shortcut_title(action);
        control.update_property(&[gtk::accessible::Property::Label(&interpolate(
            gettext("{section} navigation shortcut"),
            &[("section", &title)],
        ))]);
        let hint = Label::new(Some(&shortcut_hint(&[], "")));
        hint.add_css_class("dimmed");
        hint.set_valign(gtk::Align::Center);
        let row = adw::ActionRow::builder()
            .title(&title)
            .use_markup(false)
            .build();
        row.add_suffix(&hint);
        row.add_suffix(&control);
        expander.add_row(&row);
        controls.push((action.to_owned(), control));
        hints.push((action.to_owned(), hint));
    }

    let status = Label::builder().wrap(true).xalign(0.0).build();
    status.add_css_class("error");
    status.set_margin_start(12);
    status.set_margin_end(12);
    status.set_margin_bottom(8);
    expander.add_row(&status);

    let reset_button = Button::with_label(&gettext("Reset Defaults"));
    reset_button.set_valign(gtk::Align::Center);
    let reset_row = adw::ActionRow::builder()
        .title(gettext("Default shortcuts"))
        .subtitle(gettext(
            "Restore Ctrl+Shift+1 through 6, then click Save settings",
        ))
        .build();
    reset_row.add_suffix(&reset_button);
    expander.add_row(&reset_row);

    for (_, control) in &controls {
        let controls_for_change = controls.clone();
        let hints_for_change = hints.clone();
        let modifiers_for_change = Rc::clone(&modifiers);
        let status_for_change = status.clone();
        control.connect_selected_notify(move |_| {
            let modifiers = modifiers_for_change.borrow();
            refresh_shortcut_hints_and_status(
                &controls_for_change,
                &hints_for_change,
                &modifiers,
                &status_for_change,
            );
        });
    }

    let controls_for_reset = controls.clone();
    let hints_for_reset = hints.clone();
    let modifiers_for_reset = Rc::clone(&modifiers);
    let status_for_reset = status.clone();
    reset_button.connect_clicked(move |_| {
        {
            let mut modifiers_map = modifiers_for_reset.borrow_mut();
            for (action, _) in &controls_for_reset {
                modifiers_map.insert(
                    action.clone(),
                    vec!["control".to_owned(), "shift".to_owned()],
                );
            }
        }
        for (index, (_, control)) in controls_for_reset.iter().enumerate() {
            control.set_selected((index as u32) + 1);
        }
        refresh_shortcut_hints_and_status(
            &controls_for_reset,
            &hints_for_reset,
            &modifiers_for_reset.borrow(),
            &status_for_reset,
        );
    });

    group.add(&expander);

    ShortcutsControls {
        group,
        controls,
        hints,
        modifiers,
        status,
        reset_button,
    }
}

fn refresh_shortcut_hints_and_status(
    controls: &[(String, DropDown)],
    hints: &[(String, Label)],
    modifiers: &BTreeMap<String, Vec<String>>,
    status: &Label,
) {
    let default_modifiers = vec!["control".to_owned(), "shift".to_owned()];
    for (action, hint) in hints {
        let key = controls
            .iter()
            .find(|(candidate, _)| candidate == action)
            .and_then(|(_, control)| shortcut_key(control.selected()))
            .unwrap_or("");
        let hint_modifiers = modifiers.get(action).unwrap_or(&default_modifiers);
        hint.set_text(&shortcut_hint(hint_modifiers, key));
    }
    let mut assigned = BTreeMap::<String, String>::new();
    for (action, control) in controls {
        let index = control.selected();
        if index == 0 {
            continue;
        }
        let Some(key) = shortcut_key(index) else {
            continue;
        };
        let mut assigned_modifiers = modifiers
            .get(action)
            .cloned()
            .unwrap_or_else(|| default_modifiers.clone());
        assigned_modifiers.sort_unstable();
        let signature = format!("{}:{key}", assigned_modifiers.join("+"));
        if assigned.insert(signature, action.clone()).is_some() {
            status.set_text(&gettext(
                "Two navigation sections cannot share the same shortcut.",
            ));
            return;
        }
    }
    status.set_text("");
}
