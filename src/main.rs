use std::{env, path::PathBuf, process};

slint::include_modules!();

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let Some(path) = env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("الاستخدام: nazra <مسار الصورة>");
        process::exit(1);
    };

    let Ok(picture) = slint::Image::load_from_path(&path) else {
        eprintln!("تعذر فتح الصورة: {}", path.display());
        process::exit(1);
    };

    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();

    let window = MainWindow::new()?;
    window.set_picture(picture);
    window.set_file_name(name.into());
    window.run()?;
    Ok(())
}
