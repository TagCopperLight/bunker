use anyhow::{Context, Result, bail};
use std::{
    fs, io,
    os::unix::{fs::lchown, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub const SYSTEM_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    pub name: String,
    pub uid: u32,
    pub gid: u32,
    pub home: PathBuf,
    pub shell: String,
}

impl User {
    pub fn own(&self, path: &Path) -> Result<()> {
        if !is_root() {
            if self.uid == effective_uid() {
                return Ok(());
            }
            bail!(
                "cannot change ownership of {} to {} without root",
                path.display(),
                self.name
            );
        }
        lchown(path, Some(self.uid), Some(self.gid))
            .with_context(|| format!("setting owner of {} to {}", path.display(), self.name))
    }

    pub fn own_recursive(&self, path: &Path) -> Result<()> {
        self.own(path)?;
        let meta =
            fs::symlink_metadata(path).with_context(|| format!("inspecting {}", path.display()))?;
        if meta.is_dir() {
            for entry in
                fs::read_dir(path).with_context(|| format!("reading {}", path.display()))?
            {
                let entry = entry?;
                self.own_recursive(&entry.path())?;
            }
        }
        Ok(())
    }

    pub fn run_shell(&self, script: &str, extra_env: &[(&str, &str)]) -> Result<()> {
        let current_uid = effective_uid();
        let switching = current_uid != self.uid;
        if switching && current_uid != 0 {
            bail!(
                "cannot run command as user {} without running as root",
                self.name
            );
        }

        let mut command = Command::new("/bin/sh");
        command
            .args(["-eu", "-c", script])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env_clear();

        let path_env = if switching {
            SYSTEM_PATH.to_owned()
        } else {
            std::env::var("PATH").unwrap_or_else(|_| SYSTEM_PATH.to_owned())
        };

        command
            .env("HOME", &self.home)
            .env("USER", &self.name)
            .env("LOGNAME", &self.name)
            .env("PATH", path_env)
            .env("XDG_RUNTIME_DIR", format!("/run/user/{}", self.uid));

        for (key, value) in extra_env {
            command.env(key, value);
        }

        if self.home.is_dir() {
            command.current_dir(&self.home);
        } else {
            command.current_dir("/");
        }

        if switching {
            let groups = groups_of(&self.name, self.gid)?;
            let uid = self.uid;
            let gid = self.gid;
            unsafe {
                command.pre_exec(move || {
                    if libc::setgroups(groups.len(), groups.as_ptr()) != 0 {
                        return Err(io::Error::last_os_error());
                    }
                    if libc::setgid(gid) != 0 {
                        return Err(io::Error::last_os_error());
                    }
                    if libc::setuid(uid) != 0 {
                        return Err(io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }

        let output = command
            .output()
            .with_context(|| format!("running shell command as {}", self.name))?;
        if !output.status.success() {
            let detail = failure_detail(&output.stderr, &output.stdout);
            match output.status.code() {
                Some(code) if detail.is_empty() => bail!("exited with status {code}"),
                Some(code) => bail!("exited with status {code}: {detail}"),
                None if detail.is_empty() => bail!("terminated by signal"),
                None => bail!("terminated by signal: {detail}"),
            }
        }
        Ok(())
    }
}

fn failure_detail(stderr: &[u8], stdout: &[u8]) -> String {
    let err = String::from_utf8_lossy(stderr).trim().to_owned();
    if !err.is_empty() {
        return first_lines(&err, 4);
    }
    let out = String::from_utf8_lossy(stdout).trim().to_owned();
    first_lines(&out, 4)
}

fn first_lines(text: &str, max: usize) -> String {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .take(max)
        .collect::<Vec<_>>()
        .join(" | ")
}

pub fn effective_uid() -> u32 {
    unsafe { libc::geteuid() }
}

pub fn is_root() -> bool {
    effective_uid() == 0
}

pub fn current() -> Result<User> {
    by_uid(effective_uid())
}

pub fn resolve(name: Option<&str>) -> Result<User> {
    match name {
        Some(name) => by_name(name)?.with_context(|| format!("unknown user {name}")),
        None => current(),
    }
}

pub fn by_name(name: &str) -> Result<Option<User>> {
    Ok(all()?.into_iter().find(|user| user.name == name))
}

pub fn by_uid(uid: u32) -> Result<User> {
    all()?
        .into_iter()
        .find(|user| user.uid == uid)
        .with_context(|| format!("no user in /etc/passwd has uid {uid}"))
}

fn all() -> Result<Vec<User>> {
    let text = fs::read_to_string("/etc/passwd").context("reading /etc/passwd")?;
    parse_passwd_file(&text)
}

fn parse_passwd_file(text: &str) -> Result<Vec<User>> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(parse_passwd_line)
        .collect()
}

fn parse_passwd_line(line: &str) -> Result<User> {
    let fields: Vec<&str> = line.split(':').collect();
    let [name, _, uid, gid, _, home, shell] = fields[..] else {
        bail!("malformed line in /etc/passwd: {line}");
    };
    Ok(User {
        name: name.to_owned(),
        uid: uid.parse().context("parsing uid in /etc/passwd")?,
        gid: gid.parse().context("parsing gid in /etc/passwd")?,
        home: PathBuf::from(home),
        shell: shell.to_owned(),
    })
}

pub fn groups_of(name: &str, primary_gid: u32) -> Result<Vec<libc::gid_t>> {
    let text = fs::read_to_string("/etc/group").context("reading /etc/group")?;
    parse_groups_for(&text, name, primary_gid)
}

fn parse_groups_for(text: &str, user: &str, primary_gid: u32) -> Result<Vec<libc::gid_t>> {
    let mut gids = vec![primary_gid];
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let fields: Vec<&str> = line.split(':').collect();
        let [_, _, gid, members] = fields[..] else {
            bail!("malformed line in /etc/group: {line}");
        };
        if members.split(',').any(|member| member == user) {
            gids.push(gid.parse().context("parsing gid in /etc/group")?);
        }
    }
    gids.sort_unstable();
    gids.dedup();
    Ok(gids)
}

#[cfg(test)]
#[path = "../tests/user.rs"]
mod tests;
