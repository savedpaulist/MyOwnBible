//! Run a small reproducible graph in a separate Windows profile.
//! cargo run --example graph_preview [--features mobile-layout-preview]
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "windows")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use shell::chains::{add_node, create_chain, insert_node, parallel};
    let profile = std::env::current_exe()?
        .parent()
        .unwrap()
        .join("graph-preview-data");
    std::fs::create_dir_all(&profile)?;
    // SAFETY: the example sets a process-local path before creating threads.
    unsafe {
        std::env::set_var("APPDATA", &profile);
    }
    {
        let services = shell::AppServices::bootstrap();
        if shell::chains::list_chains(&services).is_empty() {
            let id = create_chain(&services, "Две заповеди")?.id;
            let a = add_node(&services, &id, None, vec![], "Мф 22:37".into())?;
            parallel(&services, &id, &a.id, vec![], "Мк 12:30".into())?;
            let d = add_node(&services, &id, Some(&a.id), vec![], "Мф 22:40".into())?;
            insert_node(&services, &id, None, Some(&d.id), vec![], "Мф 22:39".into())?;
            add_node(&services, &id, Some(&d.id), vec![], "Вывод".into())?;
        }
    }
    bible_ui::run();
    Ok(())
}
#[cfg(not(target_os = "windows"))]
fn main() {
    eprintln!("Preview requires an isolated Windows profile.");
}
