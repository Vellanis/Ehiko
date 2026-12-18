use crate::cli::Args;
use crate::util::{display_path, Result};
use crate::{bail, err};
use std::fs;
use std::path::{Path, PathBuf};

const MARKS: &[&str] = &["identity", "config", "backups", "journal", "agents", "recovery-saved", "session"];

enum Program {
    Remove(PathBuf),
    Cargo,
    Extension(PathBuf),
    Other(PathBuf),
}

fn user_home() -> Option<PathBuf> {
    let order: &[&str] = if cfg!(windows) { &["USERPROFILE", "HOME"] } else { &["HOME", "USERPROFILE"] };
    order.iter().find_map(|v| std::env::var_os(v).filter(|x| !x.is_empty())).map(PathBuf::from)
}

fn real(p: &Path) -> PathBuf {
    fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

fn install_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(d) = std::env::var_os("EHIKO_INSTALL_DIR").filter(|x| !x.is_empty()) {
        v.push(PathBuf::from(d));
    }
    if cfg!(windows) {
        if let Some(l) = std::env::var_os("LOCALAPPDATA").filter(|x| !x.is_empty()) {
            v.push(PathBuf::from(l).join("Programs").join("ehiko"));
        }
    } else if let Some(h) = user_home() {
        v.push(h.join(".local").join("bin"));
    }
    v.into_iter().map(|d| real(&d)).collect()
}

fn program() -> Option<Program> {
    let exe = real(&std::env::current_exe().ok()?);
    let dir = exe.parent()?.to_path_buf();
    let text = exe.to_string_lossy().replace('\\', "/").to_lowercase();
    if text.contains("/globalstorage/") || text.contains("vellanis.ehiko") {
        return Some(Program::Extension(exe));
    }
    if install_dirs().contains(&dir) {
        return Some(Program::Remove(exe));
    }
    if text.contains("/.cargo/bin/") {
        return Some(Program::Cargo);
    }
    Some(Program::Other(exe))
}

fn safe_data_dir(dir: &Path) -> Result<()> {
    if dir.parent().is_none() || user_home().is_some_and(|h| real(&h) == real(dir)) {
        bail!("{} is not an Ehiko folder, so it stays", display_path(dir));
    }
    let named = dir.file_name().is_some_and(|n| n == ".ehiko");
    if !named && !MARKS.iter().any(|m| dir.join(m).exists()) {
        bail!("{} doesn't look like an Ehiko folder, so it stays", display_path(dir));
    }
    Ok(())
}

fn project_roots() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = crate::backup::list().into_iter().map(|i| i.origin).collect();
    if let Ok(r) = crate::repo::find_root(&crate::cli::cwd()) {
        v.push(r);
    }
    v.sort();
    v.dedup();
    v
}

#[cfg(windows)]
fn remove_later(exe: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let plain = |p: &Path| p.display().to_string().trim_start_matches(r"\\?\").to_string();
    let dir = exe.parent().map(|d| d.to_path_buf()).unwrap_or_default();
    Command::new("cmd")
        .raw_arg(format!("/C ping -n 3 127.0.0.1 >NUL & del /F /Q \"{}\" & rmdir \"{}\"", plain(exe), plain(&dir)))
        .creation_flags(0x0800_0008)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let default = std::env::var_os("LOCALAPPDATA").filter(|x| !x.is_empty()).map(|l| real(&PathBuf::from(l).join("Programs").join("ehiko")));
    if default.as_deref() == Some(dir.as_path()) {
        let d = plain(&dir).replace('\'', "''");
        let script = format!(
            "$d='{d}'.TrimEnd('\\'); $p=[Environment]::GetEnvironmentVariable('Path','User'); if ($p) {{ [Environment]::SetEnvironmentVariable('Path', (($p -split ';') | Where-Object {{ $_ -and ($_.TrimEnd('\\') -ne $d) }}) -join ';', 'User') }}"
        );
        let _ = Command::new("powershell").args(["-NoProfile", "-Command", &script]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    Ok(())
}

#[cfg(not(windows))]
fn remove_later(exe: &Path) -> Result<()> {
    fs::remove_file(exe).map_err(|e| err!("couldn't remove {}: {e}", display_path(exe)))
}

pub fn uninstall(a: &Args) -> Result<()> {
    let keep_data = a.has("--keep-data");
    let home = crate::identity::home();
    let data = !keep_data && home.exists();
    if data {
        safe_data_dir(&home)?;
    }
    let extra = if keep_data { None } else { crate::backup::folder().filter(|f| f.is_dir() && f.file_name().is_some_and(|n| n == "ehiko-backups")) };
    let prog = program();
    println!("This removes Ehiko from this computer:");
    if data {
        println!("  your identity, settings, agents and backups: {}", display_path(&home));
    }
    if let Some(f) = &extra {
        println!("  the backup copies in {}", display_path(f));
    }
    match &prog {
        Some(Program::Remove(p)) => println!("  the program: {}", display_path(p)),
        _ => println!("  (the program stays, see below)"),
    }
    println!("It keeps your projects, the history in each project's .ehiko folder, and the VS Code extension.");
    if data {
        println!("To come back to your teams as the same person later, you need your recovery password or recovery words.");
    }
    if !a.has("--yes") {
        if !crate::guide::interactive() {
            bail!("nothing was removed. Add --yes to uninstall");
        }
        if crate::guide::ask("Type  uninstall  to go ahead: ")? != "uninstall" {
            println!("nothing was removed");
            return Ok(());
        }
    }
    let mut stopped = 0;
    for root in project_roots() {
        if crate::guide::host_stop(&root).unwrap_or(false) {
            stopped += 1;
        }
    }
    if stopped > 0 {
        println!("stopped hosting in {stopped} project{}", if stopped == 1 { "" } else { "s" });
    }
    if let Some(f) = &extra {
        fs::remove_dir_all(f).map_err(|e| err!("couldn't remove {}: {e}", display_path(f)))?;
        println!("removed {}", display_path(f));
    }
    if data {
        fs::remove_dir_all(&home).map_err(|e| err!("couldn't remove {}: {e}. Close anything that uses Ehiko and try again", display_path(&home)))?;
        println!("removed {}", display_path(&home));
    }
    match prog {
        Some(Program::Remove(p)) => {
            remove_later(&p)?;
            println!("removed {}", display_path(&p));
        }
        Some(Program::Cargo) => println!("the program was installed with Cargo. Remove it with  cargo uninstall ehiko"),
        Some(Program::Extension(p)) => println!("the program at {} belongs to the VS Code extension, so it stays", display_path(&p)),
        Some(Program::Other(p)) => println!("the program at {} was installed another way. Remove it with the tool you installed it with, or delete the file", display_path(&p)),
        None => {}
    }
    println!("Ehiko is uninstalled. Projects keep their files; delete a project's .ehiko folder to remove its history too");
    Ok(())
}
