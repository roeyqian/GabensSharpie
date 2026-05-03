#![windows_subsystem = "windows"]

mod core;

use std::cell::RefCell;
use std::rc::Rc;

use anyhow::Result;
use chrono::Local;
use core::config::{BaseConfig, detect_paths, init_or_load_runtime_configs, save_base_config};
use core::lang::{
    LanguagePack, detect_default_language, load_or_init_language_catalog, normalize_language_code,
};
use core::state::{AppForm, AppRow, AppState};
use slint::{ModelRc, SharedString, VecModel};

slint::include_modules!();

fn main() {
    if let Err(err) = run() {
        eprintln!("{err:#}");
    }
}

fn run() -> Result<()> {
    let runtime_configs = init_or_load_runtime_configs()?;
    let base_config_path = runtime_configs.base_path.clone();
    let mut base_config = runtime_configs.base.clone();
    let steam_local_config_path = runtime_configs.steam_path.clone();
    let paths = detect_paths()?;
    let store = Rc::new(RefCell::new(AppState::new(paths)?));
    let ui = MainWindow::new()?;
    apply_base_config_to_window(&ui, &base_config);
    let language_catalog = Rc::new(RefCell::new(load_or_init_language_catalog()?));
    let initial_language = detect_default_language();
    let language = Rc::new(RefCell::new(
        language_catalog.borrow().pack_for(&initial_language),
    ));
    apply_language(&ui, &language.borrow(), &initial_language);
    let logs = Rc::new(RefCell::new(Vec::<SharedString>::new()));
    push_log(&ui, &logs, &language.borrow().status_ready);

    let filtered_rows = Rc::new(RefCell::new(store.borrow().rows.clone()));
    refresh_list(&ui, &filtered_rows.borrow());
    ui.set_selected_category(0);

    if let Some(first) = filtered_rows.borrow().first() {
        ui.set_selected_row(0);
        fill_form(&ui, &store.borrow(), first.id);
    } else {
        ui.set_selected_row(-1);
    }

    {
        let ui_weak = ui.as_weak();
        let store = store.clone();
        let filtered_rows = filtered_rows.clone();
        ui.on_search_changed(move |query| {
            let ui = ui_weak.unwrap();
            let category = ui.get_selected_category();
            let next = filter_rows_by_query_and_category(&store.borrow(), &query, category);
            *filtered_rows.borrow_mut() = next.clone();
            refresh_list(&ui, &next);
            if let Some(first) = next.first() {
                ui.set_selected_row(0);
                fill_form(&ui, &store.borrow(), first.id);
            } else {
                ui.set_selected_row(-1);
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let store = store.clone();
        let filtered_rows = filtered_rows.clone();
        let language = language.clone();
        let logs = logs.clone();
        ui.on_category_changed(move |category| {
            let ui = ui_weak.unwrap();
            let lang = language.borrow().clone();
            ui.set_selected_category(category);
            let query = ui.get_search_text().to_string();
            let next = filter_rows_by_query_and_category(&store.borrow(), &query, category);
            *filtered_rows.borrow_mut() = next.clone();
            refresh_list(&ui, &next);
            if let Some(first) = next.first() {
                ui.set_selected_row(0);
                fill_form(&ui, &store.borrow(), first.id);
            } else {
                ui.set_selected_row(-1);
            }
            push_log(
                &ui,
                &logs,
                &format!("{}{}", lang.status_category_changed_prefix, category),
            );
        });
    }

    {
        let ui_weak = ui.as_weak();
        let store = store.clone();
        let filtered_rows = filtered_rows.clone();
        ui.on_row_selected(move |idx| {
            let ui = ui_weak.unwrap();
            let idx = idx as usize;
            ui.set_selected_row(idx as i32);
            if let Some(row) = filtered_rows.borrow().get(idx) {
                fill_form(&ui, &store.borrow(), row.id);
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let filtered_rows = filtered_rows.clone();
        let store = store.clone();
        let language = language.clone();
        let logs = logs.clone();
        ui.on_live_form_changed(move || {
            let ui = ui_weak.unwrap();
            let lang = language.borrow().clone();
            let id = ui.get_selected_app_id().parse::<u32>().unwrap_or_default();
            if id == 0 {
                return;
            }
            let form = AppForm {
                id,
                name: ui.get_selected_name().to_string(),
                sortas: ui.get_selected_sortas().to_string(),
                developer: ui.get_selected_developer().to_string(),
                publisher: ui.get_selected_publisher().to_string(),
                original_release: ui.get_selected_original_release().to_string(),
                steam_release: ui.get_selected_steam_release().to_string(),
            };
            let mut store_mut = store.borrow_mut();
            match store_mut.apply_form(&form) {
                Ok(()) => {
                    let query = ui.get_search_text().to_string();
                    let category = ui.get_selected_category();
                    let next = filter_rows_by_query_and_category(&store_mut, &query, category);
                    *filtered_rows.borrow_mut() = next.clone();
                    refresh_list(&ui, &next);
                    let mut new_index = -1;
                    for (idx, row) in next.iter().enumerate() {
                        if row.id == id {
                            new_index = idx as i32;
                            break;
                        }
                    }
                    ui.set_selected_row(new_index);
                    push_log(&ui, &logs, &lang.status_in_memory_updated);
                }
                Err(err) => push_log(
                    &ui,
                    &logs,
                    &format!("{}{}", lang.status_live_update_failed_prefix, err),
                ),
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let store = store.clone();
        let language = language.clone();
        let logs = logs.clone();
        ui.on_save_to_vdf(move || {
            let ui = ui_weak.unwrap();
            let mut store = store.borrow_mut();
            let lang = language.borrow().clone();
            match store.save_all() {
                Ok(()) => push_log(&ui, &logs, &lang.status_saved),
                Err(err) => push_log(
                    &ui,
                    &logs,
                    &format!("{}{}", lang.status_save_failed_prefix, err),
                ),
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let store = store.clone();
        let filtered_rows = filtered_rows.clone();
        let language = language.clone();
        let logs = logs.clone();
        ui.on_undo_changes(move || {
            let ui = ui_weak.unwrap();
            let lang = language.borrow().clone();
            let mut store = store.borrow_mut();
            match store.undo_from_backup() {
                Ok(()) => {
                    let query = ui.get_search_text().to_string();
                    let category = ui.get_selected_category();
                    let rows = filter_rows_by_query_and_category(&store, &query, category);
                    *filtered_rows.borrow_mut() = rows.clone();
                    refresh_list(&ui, &rows);
                    if let Some(first) = rows.first() {
                        ui.set_selected_row(0);
                        fill_form(&ui, &store, first.id);
                    } else {
                        ui.set_selected_row(-1);
                    }
                    push_log(&ui, &logs, &lang.status_undo_completed);
                }
                Err(err) => push_log(&ui, &logs, &format!("{}{}", lang.status_undo_failed_prefix, err)),
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let store = store.clone();
        let language = language.clone();
        let logs = logs.clone();
        let steam_local_config_path = steam_local_config_path.clone();
        ui.on_save_local_data(move || {
            let ui = ui_weak.unwrap();
            let store = store.borrow();
            let lang = language.borrow().clone();
            match store.save_local_data(&steam_local_config_path) {
                Ok(()) => push_log(&ui, &logs, &lang.status_saved_local),
                Err(err) => push_log(
                    &ui,
                    &logs,
                    &format!("{}{}", lang.status_save_local_failed_prefix, err),
                ),
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let store = store.clone();
        let filtered_rows = filtered_rows.clone();
        let language = language.clone();
        let logs = logs.clone();
        let steam_local_config_path = steam_local_config_path.clone();
        ui.on_load_local_data(move || {
            let ui = ui_weak.unwrap();
            let mut store = store.borrow_mut();
            let lang = language.borrow().clone();
            match store.load_local_data(&steam_local_config_path) {
                Ok(()) => {
                    let query = ui.get_search_text().to_string();
                    let category = ui.get_selected_category();
                    let rows = filter_rows_by_query_and_category(&store, &query, category);
                    *filtered_rows.borrow_mut() = rows.clone();
                    refresh_list(&ui, &rows);
                    if let Some(first) = rows.first() {
                        ui.set_selected_row(0);
                        fill_form(&ui, &store, first.id);
                    } else {
                        ui.set_selected_row(-1);
                    }
                    push_log(&ui, &logs, &lang.status_loaded_local);
                }
                Err(err) => push_log(
                    &ui,
                    &logs,
                    &format!("{}{}", lang.status_load_local_failed_prefix, err),
                ),
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let store = store.clone();
        let filtered_rows = filtered_rows.clone();
        let language = language.clone();
        let logs = logs.clone();
        ui.on_reload_data(move || {
            let ui = ui_weak.unwrap();
            let mut store = store.borrow_mut();
            let lang = language.borrow().clone();
            match store.reload() {
                Ok(()) => {
                    let query = ui.get_search_text().to_string();
                    let category = ui.get_selected_category();
                    let rows = filter_rows_by_query_and_category(&store, &query, category);
                    *filtered_rows.borrow_mut() = rows.clone();
                    refresh_list(&ui, &rows);
                    push_log(&ui, &logs, &lang.status_reloaded);
                }
                Err(err) => push_log(
                    &ui,
                    &logs,
                    &format!("{}{}", lang.status_reload_failed_prefix, err),
                ),
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let language_catalog = language_catalog.clone();
        let language = language.clone();
        let logs = logs.clone();
        ui.on_language_changed(move |lang_code| {
            let ui = ui_weak.unwrap();
            let normalized = normalize_language_code(&lang_code);
            let next = language_catalog.borrow().pack_for(normalized);
            apply_language(&ui, &next, normalized);
            push_log(&ui, &logs, &next.status_switched);
            *language.borrow_mut() = next;
        });
    }

    ui.run()?;
    update_base_config_from_window(&ui, &mut base_config);
    save_base_config(&base_config_path, &base_config)?;
    Ok(())
}

fn apply_base_config_to_window(ui: &MainWindow, base: &BaseConfig) {
    let window = ui.window();
    let width = base.window_width.max(780.0);
    let height = base.window_height.max(520.0);
    window.set_size(slint::LogicalSize::new(width, height));
    window.set_position(slint::LogicalPosition::new(
        base.window_x as f32,
        base.window_y as f32,
    ));
    ui.set_left_panel_width(clamp_left_panel_width(base.left_panel_width));
    window.set_fullscreen(base.is_fullscreen);
}

fn update_base_config_from_window(ui: &MainWindow, base: &mut BaseConfig) {
    let window = ui.window();
    let size = window.size();
    let position = window.position();
    base.is_fullscreen = window.is_fullscreen();
    base.left_panel_width = clamp_left_panel_width(ui.get_left_panel_width());

    // Keep the last normal window bounds when fullscreen is active.
    if base.is_fullscreen {
        return;
    }

    let scale = window.scale_factor().max(0.1);
    base.window_width = (size.width as f32 / scale).max(780.0);
    base.window_height = (size.height as f32 / scale).max(520.0);
    base.window_x = (position.x as f32 / scale).round() as i32;
    base.window_y = (position.y as f32 / scale).round() as i32;
}

fn clamp_left_panel_width(width: f32) -> f32 {
    width.clamp(240.0, 850.0)
}

fn refresh_list(ui: &MainWindow, rows: &[AppRow]) {
    let items: Vec<AppListItem> = rows
        .iter()
        .map(|row| AppListItem {
            id: row.id.to_string().into(),
            name: row.name.clone().into(),
            app_type: row.app_type.clone().into(),
            modified: row.modified,
        })
        .collect();
    ui.set_app_items(ModelRc::new(VecModel::from(items)));
}

fn fill_form(ui: &MainWindow, store: &AppState, app_id: u32) {
    if let Some(form) = store.form_for(app_id) {
        ui.set_selected_app_id(form.id.to_string().into());
        ui.set_selected_name(form.name.into());
        ui.set_selected_sortas(form.sortas.into());
        ui.set_selected_developer(form.developer.into());
        ui.set_selected_publisher(form.publisher.into());
        ui.set_selected_original_release(form.original_release.into());
        ui.set_selected_steam_release(form.steam_release.into());
    }
}

fn apply_language(ui: &MainWindow, lang: &LanguagePack, language_code: &str) {
    ui.set_ui_language(language_code.into());
    ui.set_label_language(lang.language_label.clone().into());
    ui.set_search_placeholder(lang.search_placeholder.clone().into());
    ui.set_label_logs(lang.label_logs.clone().into());
    ui.set_label_id(lang.label_id.clone().into());
    ui.set_label_name(lang.label_name.clone().into());
    ui.set_label_sort_as(lang.label_sort_as.clone().into());
    ui.set_label_developer(lang.label_developer.clone().into());
    ui.set_label_publisher(lang.label_publisher.clone().into());
    ui.set_label_original_date(lang.label_original_date.clone().into());
    ui.set_label_steam_date(lang.label_steam_date.clone().into());
    ui.set_button_save(lang.button_save.clone().into());
    ui.set_button_reload(lang.button_reload.clone().into());
    ui.set_button_save_local(lang.button_save_local.clone().into());
    ui.set_button_load_local(lang.button_load_local.clone().into());
    ui.set_button_undo(lang.button_undo.clone().into());
    ui.set_button_lang_zh(lang.button_lang_zh.clone().into());
    ui.set_button_lang_en(lang.button_lang_en.clone().into());
    ui.set_filter_all_text(lang.filter_all.clone().into());
    ui.set_filter_program_text(lang.filter_program.clone().into());
    ui.set_filter_dlc_text(lang.filter_dlc.clone().into());
}

fn filter_rows_by_query_and_category(store: &AppState, query: &str, category: i32) -> Vec<AppRow> {
    let rows = store.filter_rows(query);
    rows.into_iter()
        .filter(|row| match category {
            1 => !row.app_type.eq_ignore_ascii_case("dlc"),
            2 => row.app_type.eq_ignore_ascii_case("dlc"),
            _ => true,
        })
        .collect()
}


fn push_log(ui: &MainWindow, logs: &Rc<RefCell<Vec<SharedString>>>, message: &str) {
    let mut logs_ref = logs.borrow_mut();
    let timestamp = Local::now().format("%H:%M:%S");
    logs_ref.push(format!("[{}] {}", timestamp, message).into());
    if logs_ref.len() > 500 {
        let drain_to = logs_ref.len() - 500;
        logs_ref.drain(0..drain_to);
    }
    ui.set_log_lines(ModelRc::new(VecModel::from(logs_ref.clone())));
}
