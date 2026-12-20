//! Main application window: header bar, responsive navigation sidebar,
//! content stack, daemon-status banner, progress bar, non-blocking worker
//! dispatch, single-flight operation lock, and toast notifications.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::branding::APP_ICON_NAME;
use crate::dialogs::about::present_about_dialog;
use crate::dialogs::preferences::present_preferences_dialog;
use crate::model::{ServiceStatus, UiConfig};
use crate::navigation::{DESTINATIONS, Destination, spec_by_name, spec_for};
use crate::pages::{PageContext, build_page};
use crate::snapshot::{AppSnapshot, BackendPort, CommandResult, CommandStatus, UserCommand};
use crate::theme_adapter::ThemeController;

type CompletionQueue = Arc<Mutex<Vec<CommandResult>>>;
type DispatchFn = Rc<dyn Fn(UserCommand)>;
type DispatchSlot = Rc<RefCell<Option<DispatchFn>>>;

/// Build and return the primary [`adw::ApplicationWindow`].
pub(crate) fn build_window(
    app: &adw::Application,
    config: UiConfig,
    theme_controller: Rc<ThemeController>,
    backend: Arc<dyn BackendPort>,
) -> adw::ApplicationWindow {
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("OnlyFox")
        .icon_name(APP_ICON_NAME)
        .default_width(1080)
        .default_height(720)
        .build();

    let toast_overlay = adw::ToastOverlay::new();
    let split_view = adw::NavigationSplitView::new();
    split_view.set_sidebar_width_fraction(0.24);

    let breakpoint = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        720.0,
        adw::LengthUnit::Sp,
    ));
    breakpoint.add_setter(&split_view, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(breakpoint);

    // Primary menu attached to the sidebar header bar.
    let menu = gio::Menu::new();
    let app_section = gio::Menu::new();
    app_section.append(Some("Preferences"), Some("app.preferences"));
    app_section.append(Some("About OnlyFox"), Some("app.about"));
    menu.append_section(None, &app_section);

    let quit_section = gio::Menu::new();
    quit_section.append(Some("Quit"), Some("app.quit"));
    menu.append_section(None, &quit_section);

    let menu_button = gtk4::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .menu_model(&menu)
        .tooltip_text("Main Menu")
        .primary(true)
        .build();

    let sidebar_header = adw::HeaderBar::new();
    sidebar_header.pack_end(&menu_button);

    // Split primary and secondary navigation into two native ListBoxes separated
    // by a standalone 1px horizontal Separator (never nested inside a ListBoxRow,
    // which would stretch into a thick disabled bar under `.navigation-sidebar`).
    let primary_list = gtk4::ListBox::builder()
        .selection_mode(gtk4::SelectionMode::Single)
        .css_classes(["navigation-sidebar"])
        .build();
    primary_list.update_property(&[gtk4::accessible::Property::Label("Primary Navigation")]);

    let secondary_list = gtk4::ListBox::builder()
        .selection_mode(gtk4::SelectionMode::Single)
        .css_classes(["navigation-sidebar"])
        .build();
    secondary_list.update_property(&[gtk4::accessible::Property::Label("Secondary Navigation")]);

    let mut overview_row: Option<gtk4::ListBoxRow> = None;

    for spec in DESTINATIONS {
        let row_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(12)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(6)
            .margin_end(6)
            .build();
        row_box.append(&gtk4::Image::from_icon_name(spec.icon_name));
        let label = gtk4::Label::builder()
            .label(spec.title)
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        row_box.append(&label);

        let row = gtk4::ListBoxRow::builder()
            .name(spec.stack_name)
            .tooltip_text(spec.description)
            .build();
        row.set_child(Some(&row_box));
        row.update_property(&[gtk4::accessible::Property::Label(spec.title)]);

        if spec.secondary {
            secondary_list.append(&row);
        } else {
            primary_list.append(&row);
        }

        if spec.id == Destination::Overview {
            overview_row = Some(row);
        }
    }

    let sidebar_separator = gtk4::Separator::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .margin_top(6)
        .margin_bottom(6)
        .margin_start(12)
        .margin_end(12)
        .build();

    let sidebar_container = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .build();
    sidebar_container.append(&primary_list);
    sidebar_container.append(&sidebar_separator);
    sidebar_container.append(&secondary_list);

    let sidebar_scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vexpand(true)
        .child(&sidebar_container)
        .build();

    let sidebar_toolbar = adw::ToolbarView::new();
    sidebar_toolbar.add_top_bar(&sidebar_header);
    sidebar_toolbar.set_content(Some(&sidebar_scroll));

    let sidebar_page = adw::NavigationPage::builder()
        .title("OnlyFox")
        .tag("sidebar")
        .child(&sidebar_toolbar)
        .build();

    // Content header bar with Refresh button + Spinner.
    let content_header = adw::HeaderBar::new();
    let spinner = gtk4::Spinner::new();
    spinner.set_visible(false);
    let refresh_btn = gtk4::Button::builder()
        .icon_name("view-refresh-symbolic")
        .tooltip_text("Refresh all data")
        .build();
    refresh_btn.update_property(&[gtk4::accessible::Property::Label("Refresh")]);
    content_header.pack_end(&refresh_btn);
    content_header.pack_end(&spinner);

    let progress_bar = gtk4::ProgressBar::builder()
        .visible(false)
        .show_text(true)
        .build();

    let service_banner = adw::Banner::new("");
    service_banner.set_button_label(Some("Diagnostics"));

    let content_stack = gtk4::Stack::builder()
        .transition_type(gtk4::StackTransitionType::Crossfade)
        .vexpand(true)
        .hexpand(true)
        .build();

    let content_toolbar = adw::ToolbarView::new();
    content_toolbar.add_top_bar(&content_header);
    content_toolbar.add_top_bar(&progress_bar);
    content_toolbar.add_top_bar(&service_banner);
    content_toolbar.set_content(Some(&content_stack));

    let content_page = adw::NavigationPage::builder()
        .title(spec_for(Destination::Overview).title)
        .tag("content")
        .child(&content_toolbar)
        .build();

    // Shared reactive window state (UI thread only).
    let snapshot_state = Rc::new(RefCell::new(AppSnapshot::initial(
        config.service_status.clone(),
    )));
    let busy = Rc::new(Cell::new(false));
    let page_widgets: Rc<RefCell<HashMap<&'static str, gtk4::Widget>>> =
        Rc::new(RefCell::new(HashMap::new()));
    let completion_queue: CompletionQueue = Arc::new(Mutex::new(Vec::new()));

    let notify: Rc<dyn Fn(&str)> = {
        let overlay = toast_overlay.clone();
        Rc::new(move |message: &str| {
            let toast = adw::Toast::new(message);
            toast.set_timeout(4);
            overlay.add_toast(toast);
        })
    };

    let navigate: Rc<dyn Fn(Destination)> = {
        let stack = content_stack.clone();
        let page = content_page.clone();
        let split = split_view.clone();
        let p_list = primary_list.clone();
        let s_list = secondary_list.clone();
        Rc::new(move |dest: Destination| {
            let spec = spec_for(dest);
            stack.set_visible_child_name(spec.stack_name);
            page.set_title(spec.title);
            split.set_show_content(true);

            let (target_list, other_list) = if spec.secondary {
                (&s_list, &p_list)
            } else {
                (&p_list, &s_list)
            };
            other_list.unselect_all();

            let mut idx = 0;
            while let Some(row) = target_list.row_at_index(idx) {
                if row.widget_name().as_str() == spec.stack_name {
                    target_list.select_row(Some(&row));
                    break;
                }
                idx += 1;
            }
        })
    };

    let open_preferences: Rc<dyn Fn()> = {
        let win = window.clone();
        let cfg = config.clone();
        let ctrl = Rc::clone(&theme_controller);
        Rc::new(move || present_preferences_dialog(&win, &cfg, &ctrl))
    };

    let open_about: Rc<dyn Fn()> = {
        let win = window.clone();
        let cfg = config.clone();
        Rc::new(move || present_about_dialog(&win, &cfg))
    };

    // Helper that rebuilds all pages and updates banner/button state.
    let dispatch_cell: DispatchSlot = Rc::new(RefCell::new(None));

    let rebuild_all_pages: Rc<dyn Fn()> = {
        let cfg = config.clone();
        let snap_ref = Rc::clone(&snapshot_state);
        let busy_ref = Rc::clone(&busy);
        let ctrl = Rc::clone(&theme_controller);
        let nav = Rc::clone(&navigate);
        let notify_ref = Rc::clone(&notify);
        let open_prefs = Rc::clone(&open_preferences);
        let open_about_ref = Rc::clone(&open_about);
        let stack = content_stack.clone();
        let widgets = Rc::clone(&page_widgets);
        let banner = service_banner.clone();
        let refresh = refresh_btn.clone();
        let dispatch_holder = Rc::clone(&dispatch_cell);

        Rc::new(move || {
            let snap = snap_ref.borrow().clone();
            let is_busy = busy_ref.get();
            refresh.set_sensitive(!is_busy);

            match &snap.service_status {
                ServiceStatus::Connected { .. } => banner.set_revealed(false),
                ServiceStatus::Unavailable { reason } => {
                    banner.set_title(&format!("System service offline — {reason}"));
                    banner.set_revealed(true);
                }
            }

            let dispatch_fn = match dispatch_holder.borrow().as_ref() {
                Some(f) => Rc::clone(f),
                None => return,
            };

            let current_visible = stack
                .visible_child_name()
                .map(|s| s.to_string())
                .unwrap_or_else(|| spec_for(Destination::Overview).stack_name.to_owned());

            let ctx = PageContext {
                config: &cfg,
                snapshot: &snap,
                busy: is_busy,
                theme_controller: &ctrl,
                navigate: &nav,
                notify: &notify_ref,
                dispatch: &dispatch_fn,
                open_preferences: &open_prefs,
                open_about: &open_about_ref,
            };

            let mut map = widgets.borrow_mut();
            for spec in DESTINATIONS {
                if let Some(old) = map.remove(spec.stack_name) {
                    stack.remove(&old);
                }
                let new_widget = build_page(spec.id, &ctx);
                stack.add_named(&new_widget, Some(spec.stack_name));
                map.insert(spec.stack_name, new_widget);
            }
            stack.set_visible_child_name(&current_visible);
        })
    };

    // Single-flight command dispatcher preventing conflicting concurrent operations.
    let dispatch: Rc<dyn Fn(UserCommand)> = {
        let busy_ref = Rc::clone(&busy);
        let backend_ref = Arc::clone(&backend);
        let queue_ref = Arc::clone(&completion_queue);
        let notify_ref = Rc::clone(&notify);
        let snap_ref = Rc::clone(&snapshot_state);
        let rebuild_ref = Rc::clone(&rebuild_all_pages);
        let spin = spinner.clone();
        let prog = progress_bar.clone();

        Rc::new(move |command: UserCommand| {
            if busy_ref.get() {
                notify_ref("Another operation is already in progress. Please wait.");
                return;
            }
            busy_ref.set(true);
            spin.set_visible(true);
            spin.start();
            prog.set_visible(true);
            prog.set_text(Some(command.progress_label()));
            prog.pulse();
            rebuild_ref();

            // Pulse progress bar gently while background job runs.
            let pulse_busy = Rc::clone(&busy_ref);
            let pulse_bar = prog.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(180), move || {
                if pulse_busy.get() {
                    pulse_bar.pulse();
                    glib::ControlFlow::Continue
                } else {
                    glib::ControlFlow::Break
                }
            });

            let backend_worker = Arc::clone(&backend_ref);
            let queue_worker = Arc::clone(&queue_ref);
            let busy_done = Rc::clone(&busy_ref);
            let spin_done = spin.clone();
            let prog_done = prog.clone();
            let snap_done = Rc::clone(&snap_ref);
            let rebuild_done = Rc::clone(&rebuild_ref);
            let notify_done = Rc::clone(&notify_ref);

            // Spawn background worker so GTK main loop never blocks.
            let _ = std::thread::Builder::new()
                .name("onlyfox-worker".to_owned())
                .spawn(move || {
                    let result = backend_worker.execute(command);
                    if let Ok(mut guard) = queue_worker.lock() {
                        guard.push(result);
                    }
                    glib::idle_add_once(move || {
                        // Safe no-op trigger; UI drain runs in the paired poll below.
                    });
                });

            // Poll completion queue cleanly on the GTK main thread until the job completes.
            let queue_ui = Arc::clone(&queue_ref);
            glib::timeout_add_local(std::time::Duration::from_millis(60), move || {
                let maybe_res = queue_ui.lock().ok().and_then(|mut q| q.pop());
                let Some(res) = maybe_res else {
                    return glib::ControlFlow::Continue;
                };

                busy_done.set(false);
                spin_done.stop();
                spin_done.set_visible(false);
                prog_done.set_visible(false);

                if let Some(new_snap) = res.snapshot {
                    *snap_done.borrow_mut() = new_snap;
                }
                rebuild_done();

                if !res.message.is_empty() && res.status != CommandStatus::Succeeded {
                    let prefix = match res.status {
                        CommandStatus::AuthorizationDenied => "Authorization denied: ",
                        CommandStatus::ServiceUnavailable => "Service unavailable: ",
                        CommandStatus::Interrupted => "Interrupted: ",
                        CommandStatus::Unsupported => "Unsupported: ",
                        CommandStatus::Failed => "Failed: ",
                        CommandStatus::Succeeded => "",
                    };
                    notify_done(&format!("{prefix}{}", res.message));
                } else if !res.message.is_empty() && res.message != "Scan complete." {
                    notify_done(&res.message);
                }

                glib::ControlFlow::Break
            });
        })
    };

    *dispatch_cell.borrow_mut() = Some(Rc::clone(&dispatch));

    // Initial render + automatic non-blocking startup scan.
    rebuild_all_pages();

    {
        let d = Rc::clone(&dispatch);
        refresh_btn.connect_clicked(move |_| d(UserCommand::RefreshAll));
    }

    {
        let nav = Rc::clone(&navigate);
        service_banner.connect_button_clicked(move |_| nav(Destination::Diagnostics));
    }

    // Synchronize selection across primary and secondary sidebar lists.
    {
        let stack = content_stack.clone();
        let page = content_page.clone();
        let split = split_view.clone();
        let other = secondary_list.clone();
        primary_list.connect_row_selected(move |_, maybe_row| {
            if let Some(row) = maybe_row
                && let Some(spec) = spec_by_name(row.widget_name().as_str())
            {
                other.unselect_all();
                stack.set_visible_child_name(spec.stack_name);
                page.set_title(spec.title);
                split.set_show_content(true);
            }
        });
    }
    {
        let stack = content_stack.clone();
        let page = content_page.clone();
        let split = split_view.clone();
        let other = primary_list.clone();
        secondary_list.connect_row_selected(move |_, maybe_row| {
            if let Some(row) = maybe_row
                && let Some(spec) = spec_by_name(row.widget_name().as_str())
            {
                other.unselect_all();
                stack.set_visible_child_name(spec.stack_name);
                page.set_title(spec.title);
                split.set_show_content(true);
            }
        });
    }

    if let Some(row) = overview_row {
        primary_list.select_row(Some(&row));
    }
    content_stack.set_visible_child_name(spec_for(Destination::Overview).stack_name);

    register_app_actions(app, &window, &config, &open_preferences);

    split_view.set_sidebar(Some(&sidebar_page));
    split_view.set_content(Some(&content_page));
    toast_overlay.set_child(Some(&split_view));
    window.set_content(Some(&toast_overlay));

    // Kick off initial background scan right after the window is shown.
    {
        let d = Rc::clone(&dispatch);
        glib::idle_add_local_once(move || d(UserCommand::RefreshAll));
    }

    window
}

fn register_app_actions(
    app: &adw::Application,
    window: &adw::ApplicationWindow,
    config: &UiConfig,
    open_preferences: &Rc<dyn Fn()>,
) {
    let prefs_action = gio::SimpleAction::new("preferences", None);
    {
        let open_prefs = Rc::clone(open_preferences);
        prefs_action.connect_activate(move |_, _| open_prefs());
    }
    app.add_action(&prefs_action);
    app.set_accels_for_action("app.preferences", &["<Primary>comma"]);

    let about_action = gio::SimpleAction::new("about", None);
    {
        let win = window.clone();
        let cfg = config.clone();
        about_action.connect_activate(move |_, _| present_about_dialog(&win, &cfg));
    }
    app.add_action(&about_action);
    app.set_accels_for_action("app.about", &["F1"]);

    let quit_action = gio::SimpleAction::new("quit", None);
    {
        let app_clone = app.clone();
        quit_action.connect_activate(move |_, _| app_clone.quit());
    }
    app.add_action(&quit_action);
    app.set_accels_for_action("app.quit", &["<Primary>q"]);
}
