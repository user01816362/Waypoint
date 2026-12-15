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
        || true,
        Some(Box::new(failed)),
        completed,
    );
}

pub(super) fn start_catalog_request_if_current(
    manager: ManagerClient,
    command: Value,
    pending_button: Option<Button>,
    status: Label,
    pending_message: String,
    is_current: impl Fn() -> bool + 'static,
    completed: impl FnOnce(Value) + 'static,
) {
    start_catalog_request_inner(
        manager,
        command,
        pending_button,
        status,
        pending_message,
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
    is_current: impl Fn() -> bool + 'static,
    failed: Option<Box<dyn FnOnce()>>,
    completed: impl FnOnce(Value) + 'static,
) {
    status.set_text(&pending_message);
    if let Some(button) = &pending_button {
        button.set_sensitive(false);
    }
    request_async(&manager, command, move |result| {
        if let Some(button) = &pending_button {
            button.set_sensitive(true);
        }
        if !is_current() {
            return;
        }
        match result {
            Ok(response) => completed(response),
            Err(error) => {
                status.set_text(&interpolate(
                    gettext("Catalog request failed: {detail}"),
                    &[("detail", &error)],
                ));
                if let Some(callback) = failed {
                    callback();
                }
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
    status: &Label,
    generation: &Cell<u64>,
) {
    generation.set(generation.get().wrapping_add(1));
    clear_box(results);
    status.set_text(&gettext(
        "Catalogs changed. Search again to refresh package results.",
    ));
}

pub(super) fn is_lowercase_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}
