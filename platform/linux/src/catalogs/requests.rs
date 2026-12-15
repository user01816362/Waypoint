use super::*;

pub(super) fn start_catalog_request(
    manager: ManagerClient,
    command: Value,
    pending_button: Option<Button>,
    status: Label,
    pending_message: String,
    completed: impl FnOnce(Value) + 'static,
) {
    start_catalog_request_if_current(
        manager,
        command,
        pending_button,
        status,
        pending_message,
        None,
        || true,
        completed,
    );
}

pub(super) fn start_catalog_request_with_failure(
    manager: ManagerClient,
    command: Value,
    pending_button: Option<Button>,
    status: Label,
    pending_message: String,
    failed: impl FnOnce() + 'static,
    completed: impl FnOnce(Value) + 'static,
) {
    start_catalog_request_inner(
        manager,
        command,
        pending_button,
        status,
        pending_message,
        None,
        || true,
        Some(Box::new(failed)),
        completed,
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
pub(super) fn start_catalog_request_if_current(
    manager: ManagerClient,
    command: Value,
    pending_button: Option<Button>,
    status: Label,
    pending_message: String,
    details_on_failure: Option<TextView>,
    is_current: impl Fn() -> bool + 'static,
    completed: impl FnOnce(Value) + 'static,
) {
    start_catalog_request_inner(
        manager,
        command,
        pending_button,
        status,
        pending_message,
        details_on_failure,
        is_current,
        None,
        completed,
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn start_catalog_request_inner(
    manager: ManagerClient,
    command: Value,
    pending_button: Option<Button>,
    status: Label,
    pending_message: String,
    details_on_failure: Option<TextView>,
    is_current: impl Fn() -> bool + 'static,
    failed: Option<Box<dyn FnOnce()>>,
    completed: impl FnOnce(Value) + 'static,
) {
    status.set_text(&pending_message);
    if let Some(button) = &pending_button {
        button.set_sensitive(false);
    }
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(manager.request(command));
    });
    let completed = Rc::new(RefCell::new(Some(completed)));
    let completed_callback = completed.clone();
    let failed_callback = Rc::new(RefCell::new(failed));
    let failed_callback_for_error = Rc::clone(&failed_callback);
    let failed_callback_for_disconnect = Rc::clone(&failed_callback);
    let is_current = Rc::new(is_current);
    let is_current_callback = Rc::clone(&is_current);
    gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
        match receiver.try_recv() {
            Ok(Ok(response)) => {
                if let Some(button) = &pending_button {
                    button.set_sensitive(true);
                }
                if is_current_callback() {
                    if let Some(callback) = completed_callback.borrow_mut().take() {
                        callback(response);
                    }
                }
                gtk::glib::ControlFlow::Break
            }
            Ok(Err(error)) => {
                if let Some(button) = &pending_button {
                    button.set_sensitive(true);
                }
                if is_current_callback() {
                    status.set_text(&interpolate(
                        gettext("Catalog request failed: {detail}"),
                        &[("detail", &error)],
                    ));
                    if let Some(details) = &details_on_failure {
                        details.buffer().set_text(&gettext(
                            "Could not load package details. Review the status message and try again.",
                        ));
                    }
                    if let Some(callback) = failed_callback_for_error.borrow_mut().take() {
                        callback();
                    }
                }
                gtk::glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => {
                if let Some(button) = &pending_button {
                    button.set_sensitive(true);
                }
                if is_current_callback() {
                    status.set_text(&gettext(
                        "Catalog request stopped before returning a result.",
                    ));
                    if let Some(details) = &details_on_failure {
                        details.buffer().set_text(&gettext(
                            "Could not load package details. Review the status message and try again.",
                        ));
                    }
                    if let Some(callback) = failed_callback_for_disconnect.borrow_mut().take() {
                        callback();
                    }
                }
                gtk::glib::ControlFlow::Break
            }
        }
    });
}

pub(super) fn clear_box(container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

pub(super) fn invalidate_catalog_search(
    results: &GtkBox,
    details: &TextView,
    release_details_expander: &gtk::Expander,
    release_actions: &GtkBox,
    status: &Label,
    generation: &Cell<u64>,
) {
    generation.set(generation.get().wrapping_add(1));
    clear_box(results);
    clear_box(release_actions);
    release_details_expander.set_expanded(false);
    release_details_expander.set_visible(false);
    details
        .buffer()
        .set_text(&gettext("Select a package to review its metadata."));
    status.set_text(&gettext(
        "Catalogs changed. Search again to refresh package results.",
    ));
}
