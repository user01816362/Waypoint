use super::*;

pub(super) fn ask_profile_name(
    parent: &ApplicationWindow,
    title: &str,
    initial: &str,
    action: &str,
    submit: impl FnOnce(String) + 'static,
) {
    let entry = Entry::builder()
        .text(initial)
        .placeholder_text(gettext("Preset name"))
        .build();
    entry.update_property(&[gtk::accessible::Property::Label(&gettext("Preset name"))]);
    let dialog = gtk::Window::builder()
        .title(title)
        .transient_for(parent)
        .modal(true)
        .default_width(420)
        .build();
    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(20);
    content.set_margin_end(20);
    let buttons = responsive_row();
    let cancel = Button::with_label(&gettext("Cancel"));
    let accept = Button::with_label(action);
    accept.add_css_class("suggested-action");
    accept.set_sensitive(!entry.text().trim().is_empty());
    buttons.append(&cancel);
    buttons.append(&accept);
    content.append(&entry);
    content.append(&buttons);
    dialog.set_child(Some(&content));

    let accept_for_changed = accept.clone();
    entry.connect_changed(move |entry| {
        accept_for_changed.set_sensitive(!entry.text().trim().is_empty());
    });
    let accept_for_activate = accept.clone();
    entry.connect_activate(move |_| accept_for_activate.emit_clicked());

    let submit = Rc::new(RefCell::new(Some(submit)));
    let submit_for_accept = submit.clone();
    let entry_for_accept = entry.clone();
    let dialog_for_accept = dialog.clone();
    accept.connect_clicked(move |_| {
        let name = entry_for_accept.text().trim().to_owned();
        if name.is_empty() {
            return;
        }
        let submit = submit_for_accept.borrow_mut().take();
        if let Some(submit) = submit {
            submit(name);
        }
        dialog_for_accept.close();
    });
    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| dialog_for_cancel.close());
    dialog.present();
    entry.grab_focus();
}

pub(super) fn confirm_action(
    parent: &impl IsA<gtk::Window>,
    title: &str,
    detail: &str,
    action: &str,
    confirm: impl FnOnce() + 'static,
) {
    confirm_action_with_cancel(parent, title, detail, action, confirm, || {});
}

pub(super) fn confirm_action_with_cancel(
    parent: &impl IsA<gtk::Window>,
    title: &str,
    detail: &str,
    action: &str,
    confirm: impl FnOnce() + 'static,
    cancel: impl FnOnce() + 'static,
) {
    let buttons = [gettext("Cancel"), action.to_owned()];
    let dialog = build_alert_dialog(title, detail, &buttons, 0);
    choose_alert(parent, dialog, move |response| {
        if response == Some(1) {
            confirm();
        } else {
            cancel();
        }
    });
}

pub(crate) fn confirm_discard_unsaved(
    parent: &impl IsA<gtk::Widget>,
    title: &str,
    detail: &str,
    on_discard: impl FnOnce() + 'static,
    on_cancel: impl FnOnce() + 'static,
) {
    let cancel_label = gettext("Keep Editing");
    let discard_label = gettext("Discard");
    let dialog = adw::AlertDialog::builder()
        .heading(title)
        .body(detail)
        .close_response("cancel")
        .default_response("cancel")
        .build();
    dialog.add_responses(&[("cancel", &cancel_label), ("discard", &discard_label)]);
    dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
    let parent = parent.upcast_ref::<gtk::Widget>().clone();
    gtk::glib::spawn_future_local(async move {
        let response = dialog.choose_future(Some(&parent)).await;
        if response == "discard" {
            on_discard();
        } else {
            on_cancel();
        }
    });
}

pub(crate) fn confirm_unsaved_changes(
    parent: &impl IsA<gtk::Widget>,
    dirty: &crate::configuration::ConfigDirtyState,
    title: &str,
    detail: &str,
    on_proceed: impl FnOnce() + 'static,
) {
    if dirty.is_prompt_open() {
        return;
    }
    dirty.set_prompt_open(true);

    let Some(save_handler) = dirty.save_handler() else {
        let dirty_for_discard = dirty.clone();
        let dirty_for_cancel = dirty.clone();
        confirm_discard_unsaved(
            parent,
            title,
            detail,
            move || {
                dirty_for_discard.set_prompt_open(false);
                dirty_for_discard.clear();
                on_proceed();
            },
            move || {
                dirty_for_cancel.set_prompt_open(false);
            },
        );
        return;
    };

    let cancel_label = gettext("Keep Editing");
    let discard_label = gettext("Discard");
    let save_label = gettext("Save");
    let dialog = adw::AlertDialog::builder()
        .heading(title)
        .body(detail)
        .close_response("cancel")
        .default_response("save")
        .build();
    dialog.add_responses(&[
        ("cancel", &cancel_label),
        ("discard", &discard_label),
        ("save", &save_label),
    ]);
    dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
    dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    let parent = parent.upcast_ref::<gtk::Widget>().clone();
    let dirty_for_choice = dirty.clone();
    gtk::glib::spawn_future_local(async move {
        let response = dialog.choose_future(Some(&parent)).await;
        dirty_for_choice.set_prompt_open(false);
        match response.as_str() {
            "save" => {
                let dirty_for_save = dirty_for_choice.clone();
                save_handler(Box::new(move |saved| {
                    if saved {
                        dirty_for_save.clear();
                        on_proceed();
                    }
                }));
            }
            "discard" => {
                dirty_for_choice.clear();
                on_proceed();
            }
            _ => {}
        }
    });
}

pub(crate) fn open_local_folder(
    parent: &impl IsA<gtk::Window>,
    path: impl AsRef<std::path::Path>,
    on_done: impl FnOnce(Result<(), String>) + 'static,
) {
    let file = gtk::gio::File::for_path(path.as_ref());
    let launcher = gtk::FileLauncher::new(Some(&file));
    launcher.launch(
        Some(parent),
        None::<&gtk::gio::Cancellable>,
        move |result| on_done(result.map_err(|error| error.to_string())),
    );
}

pub(super) fn build_alert_dialog(
    title: &str,
    detail: &str,
    buttons: &[String],
    default_button: i32,
) -> AlertDialog {
    let button_labels = buttons.iter().map(String::as_str).collect::<Vec<_>>();
    let dialog = AlertDialog::builder().message(title).detail(detail).build();
    dialog.set_buttons(&button_labels);
    dialog.set_cancel_button(0);
    dialog.set_default_button(default_button);
    dialog
}

pub(super) fn choose_alert(
    parent: &impl IsA<gtk::Window>,
    dialog: AlertDialog,
    completed: impl FnOnce(Option<i32>) + 'static,
) {
    let parent = parent.upcast_ref::<gtk::Window>().clone();
    gtk::glib::spawn_future_local(async move {
        let response = dialog.choose_future(Some(&parent)).await.ok();
        completed(response);
    });
}

pub(super) fn plural_count(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

pub(super) fn plural_count_u64(count: u64) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}
