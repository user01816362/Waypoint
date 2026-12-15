use super::*;

#[derive(Clone)]
pub(super) struct PreferencesControls {
    pub(super) appearance_group: adw::PreferencesGroup,
    pub(super) appearance: DropDown,
    pub(super) update_channel: DropDown,
    pub(super) startup_switch: Switch,
    pub(super) automatic_download_switch: Switch,
    pub(super) loading: Rc<Cell<bool>>,
}

pub(super) fn build_preferences_controls(
    update_group: &adw::PreferencesGroup,
) -> PreferencesControls {
    let appearance_group = adw::PreferencesGroup::builder()
        .title(gettext("Appearance"))
        .build();
    let choices = [gettext("System"), gettext("Light"), gettext("Dark")];
    let choice_labels = choices.iter().map(String::as_str).collect::<Vec<_>>();
    let appearance = DropDown::from_strings(&choice_labels);
    appearance.update_property(&[gtk::accessible::Property::Label(&gettext("Color scheme"))]);
    appearance.set_valign(gtk::Align::Center);
    let appearance_row = adw::ActionRow::builder()
        .title(gettext("Color scheme"))
        .subtitle(gettext("Changes apply and save immediately"))
        .build();
    appearance_row.add_suffix(&appearance);
    appearance_group.add(&appearance_row);

    let channels = [gettext("Stable"), gettext("Nightly")];
    let channel_labels = channels.iter().map(String::as_str).collect::<Vec<_>>();
    let update_channel = DropDown::from_strings(&channel_labels);
    update_channel.update_property(&[gtk::accessible::Property::Label(&gettext(
        "App update channel",
    ))]);
    update_channel.set_valign(gtk::Align::Center);
    let channel_row = adw::ActionRow::builder()
        .title(gettext("Update channel"))
        .build();
    channel_row.add_suffix(&update_channel);
    update_group.add(&channel_row);

    let startup_switch = Switch::new();
    startup_switch.set_valign(gtk::Align::Center);
    startup_switch.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Check for updates on startup",
    ))]);
    let startup_row = adw::ActionRow::builder()
        .title(gettext("Check on startup"))
        .build();
    startup_row.add_suffix(&startup_switch);
    update_group.add(&startup_row);

    let automatic_download_switch = Switch::new();
    automatic_download_switch.set_valign(gtk::Align::Center);
    automatic_download_switch.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Stage updates automatically at startup",
    ))]);
    let automatic_download_row = adw::ActionRow::builder()
        .title(gettext("Auto-stage at startup"))
        .subtitle(gettext(
            "Downloads and verifies without auto-installing or relaunching",
        ))
        .build();
    automatic_download_row.add_suffix(&automatic_download_switch);
    update_group.add(&automatic_download_row);

    PreferencesControls {
        appearance_group,
        appearance,
        update_channel,
        startup_switch,
        automatic_download_switch,
        loading: Rc::new(Cell::new(true)),
    }
}

pub(super) fn wire_auto_persist_appearance(
    prefs: &PreferencesControls,
    manager: &ManagerClient,
    settings_snapshot: &Rc<RefCell<Option<Value>>>,
    status: &Label,
) {
    let loading = Rc::clone(&prefs.loading);
    let manager = manager.clone();
    let settings_snapshot = Rc::clone(settings_snapshot);
    let status = status.clone();
    prefs.appearance.connect_selected_notify(move |dropdown| {
        let selected = dropdown.selected();
        apply_appearance(selected);
        if loading.get() {
            return;
        }
        let Some(mut settings) = settings_snapshot.borrow().clone() else {
            return;
        };
        let Some(object) = settings.as_object_mut() else {
            return;
        };
        object.insert(
            "appearance".to_owned(),
            Value::String(appearance_name(selected).to_owned()),
        );
        let updated = Value::Object(object.clone());
        let snapshot_for_done = Rc::clone(&settings_snapshot);
        let status_for_done = status.clone();
        let saved_copy = updated.clone();
        async_bridge::request_async(
            &manager,
            json!({
                "type": "save-settings",
                "settings": updated
            }),
            move |result| match result {
                Ok(_) => {
                    *snapshot_for_done.borrow_mut() = Some(saved_copy);
                    status_for_done.set_text(&gettext("Appearance saved."));
                }
                Err(error) => status_for_done.set_text(&interpolate(
                    gettext("Could not save appearance: {detail}"),
                    &[("detail", &error)],
                )),
            },
        );
    });
}

pub(super) fn appearance_name(selected: u32) -> &'static str {
    match selected {
        1 => "light",
        2 => "dark",
        _ => "system",
    }
}

pub(super) fn appearance_index(value: Option<&str>) -> u32 {
    match value {
        Some("light") => 1,
        Some("dark") => 2,
        _ => 0,
    }
}

pub(super) fn apply_appearance(selected: u32) {
    let scheme = match selected {
        1 => ColorScheme::ForceLight,
        2 => ColorScheme::ForceDark,
        _ => ColorScheme::Default,
    };
    StyleManager::default().set_color_scheme(scheme);
}
