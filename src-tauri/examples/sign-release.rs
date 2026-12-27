//! Export signed Windows update assets locally for publication with GitHub CLI.
use pcc_launcher_lib::commands::update::sign_release;
use std::{
    env,
    error::Error,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

fn write_asset(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(data)?;
    file.sync_all()
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [exe, notes_file, output] = args.as_slice() else {
        return Err("用法：sign-release <原始 EXE> <UTF-8 更新说明文件> <新输出目录>".into());
    };
    if output.try_exists()? {
        return Err("输出路径已存在，请指定新的目录。".into());
    }
    let notes = fs::read_to_string(notes_file)?;
    let (program, manifest) = sign_release(exe, &notes)?;

    let (program, patches) = tokio::runtime::Runtime::new()?.block_on(
        pcc_launcher_lib::commands::update::release_patches(program, &manifest),
    )?;
    // Claim the directory exclusively, then write the manifest last.
    fs::create_dir(output)?;
    write_asset(&output.join("XML.exe"), &program)?;
    for (name, data) in patches {
        write_asset(&output.join(name), &data)?;
    }
    write_asset(&output.join("XML-update.json"), &manifest)?;
    println!(
        "已在 {} 生成 XML v{} 的签名更新文件，尚未上传。",
        output.display(),
        env!("CARGO_PKG_VERSION")
    );
    Ok(())
}
