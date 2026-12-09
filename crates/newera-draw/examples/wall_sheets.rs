//! Writes the installation sheets of a project: `wall_sheets <project> <out.pdf>`.
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cache = std::env::temp_dir().join("newera-wall-sheets");
    let (project, _) =
        newera_core::open_project(std::path::Path::new(&args[1]), &cache).expect("open");
    let (name, home) = &project.variants[project.active];
    let options = newera_draw::PdfOptions {
        title: name.clone(),
        ..newera_draw::PdfOptions::default()
    };
    let pdf = newera_draw::walls_to_a4_pdf(home, &home.walls, &options);
    std::fs::write(&args[2], pdf).expect("write");
}
