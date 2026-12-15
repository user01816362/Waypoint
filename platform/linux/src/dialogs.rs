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
        .placeholder_text(gettext("Profile name"))
        .build();
    entry.update_property(&[gtk::accessible::Property::Label(&gettext("Profile name"))]);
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
    gtk::glib::MainContext::default().spawn_local(async move {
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
