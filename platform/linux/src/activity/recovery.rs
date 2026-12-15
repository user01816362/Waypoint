use super::*;

#[derive(Clone)]
pub(crate) struct RecoveryContext {
    pub(crate) manager: ManagerClient,
    pub(crate) rows: GtkBox,
    pub(crate) status: Label,
    pub(crate) window: ApplicationWindow,
    pub(crate) banner: adw::Banner,
}

impl RecoveryContext {
    fn set_status(&self, message: &str) {
        self.status.set_text(message);
    }
}

pub(crate) fn update_recovery_banner(banner: &adw::Banner, count: usize) {
    if count == 0 {
        banner.set_revealed(false);
        return;
    }
    let title = interpolate(
        ngettext(
            "{count} pending package recovery operation",
            "{count} pending package recovery operations",
            plural_count(count),
        ),
        &[("count", &count.to_string())],
    );
    banner.set_title(&title);
    banner.set_revealed(true);
}

pub(crate) fn refresh_package_recovery(
    context: &RecoveryContext,
    completion_status: Option<String>,
) {
    clear_recovery_rows(&context.rows);
    context.set_status(&gettext("Checking package store…"));
    let ctx = context.clone();
    start_recovery_request(
        context.manager.clone(),
        json!({"type": "list-package-recovery"}),
        context.status.clone(),
        move |operations| {
            let Some(operations) = operations.as_array() else {
                update_recovery_banner(&ctx.banner, 0);
                ctx.set_status(&gettext("Manager returned an invalid recovery list."));
                return;
            };
            if operations.iter().any(|operation| {
                operation
                    .get("operation_id")
                    .and_then(Value::as_str)
                    .is_none()
                    || operation.get("kind").and_then(Value::as_str).is_none()
            }) {
                update_recovery_banner(&ctx.banner, 0);
                ctx.set_status(&gettext("Manager returned an invalid recovery list."));
                return;
            }
            update_recovery_banner(&ctx.banner, operations.len());
            if operations.is_empty() {
                let empty = Label::builder()
                    .label(gettext("No incomplete package-store operations."))
                    .wrap(true)
                    .xalign(0.0)
                    .build();
                empty.add_css_class("dimmed");
                ctx.rows.append(&empty);
                let done_message =
                    completion_status.unwrap_or_else(|| gettext("No pending recovery."));
                ctx.status.set_text(&done_message);
                return;
            }
            clear_recovery_rows(&ctx.rows);
            for operation in operations {
                let operation_id = operation
                    .get("operation_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let kind = operation
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let kind_label = if kind == "interrupted-uninstall" {
                    gettext("Interrupted package removal")
                } else {
                    gettext("Incomplete package staging")
                };
                let label_text = interpolate(
                    gettext("{kind}: {id}"),
                    &[("kind", &kind_label), ("id", operation_id)],
                );
                let row = GtkBox::new(Orientation::Horizontal, 8);
                row.set_margin_top(4);
                row.set_margin_bottom(4);
                let label = Label::builder()
                    .label(label_text)
                    .hexpand(true)
                    .wrap(true)
                    .xalign(0.0)
                    .build();
                let review = Button::with_label(&gettext("Review"));
                review.set_valign(gtk::Align::Center);
                review.set_tooltip_text(Some(&gettext(
                    "Inspect owned files and available recovery actions.",
                )));
                let ctx_for_review = ctx.clone();
                let operation_id = operation_id.to_owned();
                review.connect_clicked(move |_| {
                    review_package_recovery(&ctx_for_review, &operation_id);
                });
                row.append(&label);
                row.append(&review);
                ctx.rows.append(&row);
            }
            ctx.status.set_text(&completion_status.unwrap_or_else(|| {
                interpolate(
                    ngettext(
                        "{count} pending recovery item.",
                        "{count} pending recovery items.",
                        plural_count(operations.len()),
                    ),
                    &[("count", &operations.len().to_string())],
                )
            }));
        },
    );
}

fn clear_recovery_rows(rows: &GtkBox) {
    while let Some(child) = rows.first_child() {
        rows.remove(&child);
    }
}

fn review_package_recovery(context: &RecoveryContext, operation_id: &str) {
    context.set_status(&gettext("Verifying the selected recovery operation…"));
    let ctx = context.clone();
    let operation_id = operation_id.to_owned();
    start_recovery_request(
        context.manager.clone(),
        json!({"type": "preview-package-recovery", "operation_id": operation_id}),
        context.status.clone(),
        move |preview| {
            let unknown = gettext("Unknown");
            let kind = preview
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let kind_label = match kind {
                "interrupted-uninstall" => gettext("Interrupted package removal"),
                "incomplete-staging" => gettext("Incomplete package staging"),
                _ => unknown.clone(),
            };
            let file_entries = preview
                .get("affected_files")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let files = file_entries
                .iter()
                .take(20)
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n");
            let package = preview
                .get("package_id")
                .and_then(Value::as_str)
                .unwrap_or(&unknown);
            let version = preview
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or(&unknown);
            let byte_count = preview
                .get("total_file_bytes")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let total_file_count = preview
                .get("total_file_count")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let shown_file_count = file_entries.len().min(20);
            let reason = match preview
                .get("reason_code")
                .and_then(Value::as_str)
                .unwrap_or("")
            {
                "ownership-record-missing" => {
                    gettext("The operation has no complete ownership record.")
                }
                "destination-exists" => {
                    gettext("A package with this ID and version already exists.")
                }
                "ownership-verification-failed" => {
                    gettext("The saved package files do not match their ownership record.")
                }
                "incomplete-staging" => {
                    gettext("Incomplete staging can only be discarded after review.")
                }
                "verification-required" => {
                    gettext("Review to verify these package files before restoring.")
                }
                _ => String::new(),
            };
            let operation_line = interpolate(gettext("Operation: {id}"), &[("id", &operation_id)]);
            let type_line = interpolate(gettext("Type: {kind}"), &[("kind", &kind_label)]);
            let truncation = if total_file_count > shown_file_count as u64 {
                interpolate(
                    gettext("Showing {shown} of {total} owned files."),
                    &[
                        ("shown", &shown_file_count.to_string()),
                        ("total", &total_file_count.to_string()),
                    ],
                )
            } else {
                String::new()
            };
            let detail = if files.is_empty() {
                format!(
                    "{operation_line}\n{type_line}\n\n{}",
                    if reason.is_empty() {
                        gettext("No owned file list is available.")
                    } else {
                        reason.clone()
                    }
                )
            } else {
                let package_line = interpolate(
                    gettext("Package: {package} {version}"),
                    &[("package", package), ("version", version)],
                );
                let data_line = interpolate(
                    gettext("Owned data: {bytes} bytes"),
                    &[("bytes", &byte_count.to_string())],
                );
                let owned_files = interpolate(
                    gettext("Owned files: {count}"),
                    &[("count", &total_file_count.to_string())],
                );
                format!(
                    "{operation_line}\n{type_line}\n{package_line}\n{data_line}\n{owned_files}\n{}\n{}\n\n{}\n{}",
                    truncation,
                    reason,
                    gettext("Affected files:"),
                    files
                )
            };
            let can_restore = preview.get("can_restore").and_then(Value::as_bool) == Some(true);
            let is_uninstall = kind == "interrupted-uninstall";
            let action = if is_uninstall && can_restore {
                gettext("Restore package")
            } else if !is_uninstall {
                gettext("Discard incomplete data")
            } else {
                gettext("Close")
            };
            let command_type = if is_uninstall {
                "restore-package-recovery"
            } else {
                "discard-package-recovery"
            };
            let ctx_for_confirm = ctx.clone();
            let operation_id_for_action = operation_id.clone();
            confirm_action(
                &ctx.window,
                &gettext("Review package-store recovery"),
                &detail,
                &action,
                move || {
                    if is_uninstall && !can_restore {
                        return;
                    }
                    ctx_for_confirm
                        .status
                        .set_text(&gettext("Applying the reviewed recovery action…"));
                    let ctx_for_refresh = ctx_for_confirm.clone();
                    start_recovery_request(
                        ctx_for_confirm.manager.clone(),
                        json!({
                            "type": command_type,
                            "operation_id": operation_id_for_action,
                            "confirmed": true
                        }),
                        ctx_for_confirm.status.clone(),
                        move |_| {
                            let message = gettext("Recovery action completed.");
                            ctx_for_refresh.status.set_text(&message);
                            refresh_package_recovery(&ctx_for_refresh, Some(message));
                        },
                    );
                },
            );
        },
    );
}

fn start_recovery_request(
    manager: ManagerClient,
    command: Value,
    status: Label,
    completed: impl FnOnce(Value) + 'static,
) {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(manager.request(command));
    });
    let completed = Rc::new(RefCell::new(Some(completed)));
    let completed_callback = completed.clone();
    gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
        match receiver.try_recv() {
            Ok(Ok(response)) => {
                if let Some(callback) = completed_callback.borrow_mut().take() {
                    callback(response);
                }
                gtk::glib::ControlFlow::Break
            }
            Ok(Err(error)) => {
                status.set_text(&interpolate(
                    gettext("Recovery request failed: {detail}"),
                    &[("detail", &error)],
                ));
                gtk::glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => {
                status.set_text(&gettext(
                    "Recovery request stopped before returning a result.",
                ));
                gtk::glib::ControlFlow::Break
            }
        }
    });
}
