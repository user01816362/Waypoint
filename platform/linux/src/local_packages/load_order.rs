use super::*;

impl ModWorkspace {
    pub(super) fn reorder_mod(&self, package_id: &str, target_index: usize) {
        let Some(profile) = self.active_profile.borrow().clone() else {
            return;
        };
        if self.is_any_busy() {
            self.status
                .set_text(&gettext("Wait for the current package change to finish."));
            return;
        }
        self.set_operation_busy(true);
        let ws = self.clone();
        run_request(
            self.manager.clone(),
            json!({
                "type": "reorder-profile-mod",
                "profile_id": profile.id,
                "package_id": package_id,
                "target_index": target_index,
                "expected_revision": profile.revision
            }),
            None,
            self.status.clone(),
            gettext("Updating load order…"),
            move |result| {
                ws.set_operation_busy(false);
                let message = match result {
                    Ok(_) => gettext("Load order updated."),
                    Err(error) => interpolate(
                        gettext("Could not update load order: {detail}"),
                        &[("detail", &error)],
                    ),
                };
                load_active_profile(&ws, Some(message));
            },
        );
    }
}

pub(super) fn attach_load_order_dnd(
    ws: &ModWorkspace,
    row: &GtkBox,
    drag_handle: &impl IsA<gtk::Widget>,
    package_id: &str,
    target_index: usize,
) {
    let source = gtk::DragSource::new();
    source.set_actions(gtk::gdk::DragAction::MOVE);
    let drag_pkg = package_id.to_owned();
    source.connect_prepare(move |_, _, _| {
        Some(gtk::gdk::ContentProvider::for_value(&drag_pkg.to_value()))
    });
    drag_handle.add_controller(source);

    let drop_target = gtk::DropTarget::new(String::static_type(), gtk::gdk::DragAction::MOVE);
    let row_for_enter = row.downgrade();
    drop_target.connect_enter(move |_, _, _| {
        if let Some(widget) = row_for_enter.upgrade() {
            widget.add_css_class("waypoint-drop-target");
        }
        gtk::gdk::DragAction::MOVE
    });
    let row_for_leave = row.downgrade();
    drop_target.connect_leave(move |_| {
        if let Some(widget) = row_for_leave.upgrade() {
            widget.remove_css_class("waypoint-drop-target");
        }
    });
    let row_for_drop = row.downgrade();
    let ws_for_drop = ws.clone();
    let target_pkg = package_id.to_owned();
    drop_target.connect_drop(move |_, value, _, _| {
        if let Some(widget) = row_for_drop.upgrade() {
            widget.remove_css_class("waypoint-drop-target");
        }
        let Ok(dragged_id) = value.get::<String>() else {
            return false;
        };
        if dragged_id.is_empty() || dragged_id == target_pkg {
            return false;
        }
        ws_for_drop.reorder_mod(&dragged_id, target_index);
        true
    });
    row.add_controller(drop_target);
}
