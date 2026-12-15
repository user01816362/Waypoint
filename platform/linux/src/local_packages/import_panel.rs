use super::*;

pub(crate) fn add_local_packages_section(
    content: &GtkBox,
    manager: Result<ManagerClient, String>,
    parent: &ApplicationWindow,
    stack: &adw::ViewStack,
    workspace: crate::WorkspaceContext,
    open_config: crate::OpenConfigAction,
) -> Rc<dyn Fn()> {
    let main_pane = GtkBox::new(Orientation::Vertical, 10);
    main_pane.set_hexpand(true);
    main_pane.set_vexpand(true);

    // 1. Game Hero + Profile Health Bar
    let hero_bar = GtkBox::new(Orientation::Horizontal, 10);
    hero_bar.set_hexpand(true);

    let back_content = GtkBox::new(Orientation::Horizontal, 4);
    back_content.append(&gtk::Image::from_icon_name("go-previous-symbolic"));
    back_content.append(&Label::new(Some(&gettext("Library"))));
    let back_button = Button::builder().child(&back_content).build();
    back_button.add_css_class("flat");
    back_button.set_valign(gtk::Align::Center);
    let back_stack = stack.downgrade();
    back_button.connect_clicked(move |_| {
        if let Some(stack) = back_stack.upgrade() {
            stack.set_visible_child_name("library");
        }
    });
    hero_bar.append(&back_button);

    let hero_text = GtkBox::new(Orientation::Vertical, 2);
    hero_text.set_hexpand(true);
    hero_text.set_valign(gtk::Align::Center);
    let hero_title = Label::builder()
        .label(gettext("Mods"))
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .xalign(0.0)
        .build();
    hero_title.add_css_class("title-3");
    let hero_meta = Label::builder()
        .label(gettext("Loading active preset…"))
        .xalign(0.0)
        .build();
    hero_meta.add_css_class("dimmed");
    hero_meta.add_css_class("caption");
    hero_text.append(&hero_title);
    hero_text.append(&hero_meta);
    hero_bar.append(&hero_text);

    let health_popover = gtk::Popover::new();
    let health_content = GtkBox::new(Orientation::Vertical, 8);
    health_content.set_margin_top(12);
    health_content.set_margin_bottom(12);
    health_content.set_margin_start(14);
    health_content.set_margin_end(14);
    health_content.set_size_request(340, -1);
    health_popover.set_child(Some(&health_content));

    let health_button = gtk::MenuButton::builder()
        .popover(&health_popover)
        .visible(false)
        .valign(gtk::Align::Center)
        .build();
    let health_label = gettext("Profile health");
    health_button.update_property(&[gtk::accessible::Property::Label(&health_label)]);
    health_button.set_tooltip_text(Some(&health_label));
    hero_bar.append(&health_button);
    main_pane.append(&hero_bar);

    // 2. Compact Toolbar
    let toolbar = crate::responsive_row();
    let search = Entry::builder()
        .placeholder_text(gettext("Search mods…"))
        .hexpand(true)
        .build();
    search.update_property(&[gtk::accessible::Property::Label(&gettext("Search mods"))]);
    let filter_labels = [gettext("All"), gettext("Enabled"), gettext("Disabled")];
    let filter_refs = filter_labels.iter().map(String::as_str).collect::<Vec<_>>();
    let filter = DropDown::from_strings(&filter_refs);
    filter.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Filter mods by state",
    ))]);
    let sort_labels = [
        gettext("Load Order"),
        gettext("Name"),
        gettext("Enabled"),
        gettext("Updates"),
        gettext("Conflicts"),
    ];
    let sort_refs = sort_labels.iter().map(String::as_str).collect::<Vec<_>>();
    let sort = DropDown::from_strings(&sort_refs);
    sort.update_property(&[gtk::accessible::Property::Label(&gettext("Sort mods"))]);

    let import = Button::with_label(&gettext("Import…"));
    import.add_css_class("suggested-action");
    import.set_tooltip_text(Some(&gettext(
        "Import a local ZIP, DLL, dylib, or SO mod archive (or drop files here).",
    )));
    import.set_sensitive(false);
    let update_all = Button::with_label(&gettext("Update All"));
    update_all.set_sensitive(false);
    let enable_all = Button::with_label(&gettext("Enable All"));
    enable_all.set_sensitive(false);
    let disable_all = Button::with_label(&gettext("Disable All"));
    disable_all.set_sensitive(false);
    let refresh = Button::from_icon_name("view-refresh-symbolic");
    refresh.add_css_class("flat");
    let refresh_label = gettext("Refresh mods");
    refresh.set_tooltip_text(Some(&refresh_label));
    refresh.update_property(&[gtk::accessible::Property::Label(&refresh_label)]);

    toolbar.append(&search);
    toolbar.append(&filter);
    toolbar.append(&sort);
    toolbar.append(&import);
    toolbar.append(&update_all);
    toolbar.append(&enable_all);
    toolbar.append(&disable_all);
    toolbar.append(&refresh);
    main_pane.append(&toolbar);

    // 3. Contextual Bulk Action Bar
    let bulk_bar = GtkBox::new(Orientation::Horizontal, 8);
    bulk_bar.add_css_class("waypoint-bulk-bar");
    bulk_bar.set_visible(false);
    let bulk_label = Label::builder().xalign(0.0).hexpand(true).build();
    bulk_label.add_css_class("heading");
    let bulk_enable = Button::with_label(&gettext("Enable"));
    let bulk_disable = Button::with_label(&gettext("Disable"));
    let bulk_remove = Button::with_label(&gettext("Remove"));
    bulk_remove.add_css_class("destructive-action");
    let bulk_clear = Button::with_label(&gettext("Clear"));
    bulk_clear.add_css_class("flat");
    bulk_bar.append(&bulk_label);
    bulk_bar.append(&bulk_enable);
    bulk_bar.append(&bulk_disable);
    bulk_bar.append(&bulk_remove);
    bulk_bar.append(&bulk_clear);
    main_pane.append(&bulk_bar);

    let status = Label::builder().wrap(true).xalign(0.0).build();
    status.add_css_class("dimmed");
    status.add_css_class("caption");
    main_pane.append(&status);

    let rows = GtkBox::new(Orientation::Vertical, 6);
    rows.set_hexpand(true);
    let search_empty = Label::builder()
        .label(gettext("No mods match this filter."))
        .wrap(true)
        .xalign(0.0)
        .build();
    search_empty.add_css_class("dimmed");
    search_empty.set_visible(false);
    let list_body = GtkBox::new(Orientation::Vertical, 8);
    list_body.append(&rows);
    list_body.append(&search_empty);
    let list_scroll = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&list_body)
        .build();
    main_pane.append(&list_scroll);

    // 4. Trailing Master-Detail Inspector via adw::OverlaySplitView
    let inspector_box = GtkBox::new(Orientation::Vertical, 12);
    inspector_box.set_margin_top(14);
    inspector_box.set_margin_bottom(14);
    inspector_box.set_margin_start(14);
    inspector_box.set_margin_end(14);
    let inspector_scroll = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&inspector_box)
        .build();
    inspector_scroll.add_css_class("card");

    let split_view = adw::OverlaySplitView::builder()
        .content(&main_pane)
        .sidebar(&inspector_scroll)
        .sidebar_position(gtk::PackType::End)
        .show_sidebar(false)
        .min_sidebar_width(300.0)
        .max_sidebar_width(380.0)
        .sidebar_width_fraction(0.32)
        .hexpand(true)
        .vexpand(true)
        .build();
    content.append(&split_view);

    let manager = match manager {
        Ok(manager) => manager,
        Err(error) => {
            hero_meta.set_text(&interpolate(
                gettext("Profile data unavailable: {detail}"),
                &[("detail", &error)],
            ));
            status.set_text(&gettext("Local package management is unavailable."));
            refresh.set_sensitive(false);
            return Rc::new(|| {});
        }
    };

    let ws = ModWorkspace {
        manager,
        stack: stack.clone(),
        window: parent.clone(),
        workspace: workspace.clone(),
        open_config,
        active_profile: Rc::new(RefCell::new(None)),
        load_order: Rc::new(RefCell::new(Vec::new())),
        mods: Rc::new(RefCell::new(Vec::new())),
        file_conflicts: Rc::new(RefCell::new(Vec::new())),
        health: Rc::new(RefCell::new(HealthSnapshot::default())),
        selected_ids: Rc::new(RefCell::new(BTreeSet::new())),
        inspected_id: Rc::new(RefCell::new(None)),
        eligible_updates: Rc::new(RefCell::new(Vec::new())),
        rendered_rows: Rc::new(RefCell::new(Vec::new())),
        busy: Rc::new(Cell::new(false)),
        load_generation: Rc::new(Cell::new(0_u64)),
        hero_title,
        hero_meta,
        health_button,
        health_popover,
        health_content,
        search,
        filter,
        sort,
        import,
        update_all,
        enable_all,
        disable_all,
        refresh,
        bulk_bar,
        bulk_label,
        bulk_enable,
        bulk_disable,
        bulk_remove,
        bulk_clear,
        status,
        rows,
        search_empty,
        split_view,
        inspector_box,
    };

    let ws_for_ctx = ws.clone();
    workspace.on_change(Rc::new(move || ws_for_ctx.refresh_hero()));

    let ws_for_search = ws.clone();
    ws.search.connect_changed(move |_| {
        ws_for_search.apply_search_filter();
    });
    let ws_for_filter = ws.clone();
    ws.filter.connect_selected_notify(move |_| {
        ws_for_filter.apply_search_filter();
    });
    let ws_for_sort = ws.clone();
    ws.sort.connect_selected_notify(move |_| {
        render_mod_list(&ws_for_sort);
    });

    let ws_for_reload = ws.clone();
    let reload_profile: Rc<dyn Fn()> = Rc::new(move || {
        if ws_for_reload.busy.get() {
            return;
        }
        load_active_profile(&ws_for_reload, None);
    });

    let pending_navigation_refresh = Rc::new(Cell::new(false));
    let reload_for_navigation = Rc::clone(&reload_profile);
    let pending_for_navigation = Rc::clone(&pending_navigation_refresh);
    let busy_for_navigation = Rc::clone(&ws.busy);
    stack.connect_visible_child_name_notify(move |stack| {
        if stack.visible_child_name().as_deref() != Some("mods") {
            return;
        }
        if !busy_for_navigation.get() {
            reload_for_navigation();
            return;
        }
        if pending_for_navigation.replace(true) {
            return;
        }
        let stack = stack.downgrade();
        let busy = Rc::clone(&busy_for_navigation);
        let pending = Rc::clone(&pending_for_navigation);
        let reload = Rc::downgrade(&reload_for_navigation);
        gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
            let Some(stack) = stack.upgrade() else {
                pending.set(false);
                return gtk::glib::ControlFlow::Break;
            };
            if stack.visible_child_name().as_deref() != Some("mods") {
                pending.set(false);
                return gtk::glib::ControlFlow::Break;
            }
            if busy.get() {
                return gtk::glib::ControlFlow::Continue;
            }
            pending.set(false);
            if let Some(reload) = reload.upgrade() {
                reload();
            }
            gtk::glib::ControlFlow::Break
        });
    });

    let ws_for_refresh = ws.clone();
    ws.refresh.connect_clicked(move |_| {
        load_active_profile(&ws_for_refresh, None);
    });
    let ws_for_update_all = ws.clone();
    ws.update_all.connect_clicked(move |_| {
        let candidates = ws_for_update_all.eligible_updates.borrow().clone();
        ws_for_update_all.review_updates(candidates);
    });
    let ws_for_enable_all = ws.clone();
    ws.enable_all.connect_clicked(move |_| {
        ws_for_enable_all.set_all_enabled(true);
    });
    let ws_for_disable_all = ws.clone();
    ws.disable_all.connect_clicked(move |_| {
        ws_for_disable_all.set_all_enabled(false);
    });

    let ws_for_bulk_enable = ws.clone();
    ws.bulk_enable.connect_clicked(move |_| {
        let ids = ws_for_bulk_enable
            .selected_ids
            .borrow()
            .iter()
            .cloned()
            .collect();
        ws_for_bulk_enable.run_bulk_toggle(ids, true);
    });
    let ws_for_bulk_disable = ws.clone();
    ws.bulk_disable.connect_clicked(move |_| {
        let ids = ws_for_bulk_disable
            .selected_ids
            .borrow()
            .iter()
            .cloned()
            .collect();
        ws_for_bulk_disable.run_bulk_toggle(ids, false);
    });
    let ws_for_bulk_remove = ws.clone();
    ws.bulk_remove.connect_clicked(move |_| {
        let ids = ws_for_bulk_remove
            .selected_ids
            .borrow()
            .iter()
            .cloned()
            .collect();
        ws_for_bulk_remove.run_bulk_remove(ids);
    });
    let ws_for_bulk_clear = ws.clone();
    ws.bulk_clear.connect_clicked(move |_| {
        ws_for_bulk_clear.clear_selection();
    });

    let ws_for_import = ws.clone();
    let review_file = Rc::new(move |file: Option<gtk::gio::File>| {
        if !ws_for_import.import.is_sensitive() {
            return;
        }
        let Some(profile) = ws_for_import.active_profile.borrow().clone() else {
            ws_for_import.status.set_text(&gettext(
                "Create and select a profile before importing a local package.",
            ));
            return;
        };
        choose_local_package(&ws_for_import, file, profile);
    });
    let picker = Rc::clone(&review_file);
    ws.import.connect_clicked(move |_| picker(None));
    let drop = gtk::DropTarget::new(gtk::gio::File::static_type(), gtk::gdk::DragAction::COPY);
    drop.connect_drop(move |_, value, _, _| {
        let Ok(file) = value.get::<gtk::gio::File>() else {
            return false;
        };
        review_file(Some(file));
        true
    });
    content.add_controller(drop);

    reload_profile
}
