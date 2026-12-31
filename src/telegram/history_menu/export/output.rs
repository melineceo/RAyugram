//! Incremental writers. No in-memory copy of a whole chat or attachment.
//! Work takes place in a new private directory until both writers finish.
use super::{Done, Format, Job, html::Html, record::Record};
use crate::storage::protected;
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
};

pub(super) struct Stage {
    root: PathBuf,
    parent: PathBuf,
    subfolder: bool,
}

impl Stage {
    fn new(job: &Job) -> Result<Self> {
        job.options.validate()?;
        let folder = &job.options.folder;
        fs::create_dir_all(folder)?;
        ensure!(
            protected::directory(folder)?,
            "Папка для экспорта недоступна."
        );
        let parent = fs::canonicalize(folder)?;
        let subfolder = crate::config::DownloadFolder::Default
            .directory()
            .and_then(|p| p.canonicalize().ok())
            .as_ref()
            == Some(&parent)
            || fs::read_dir(&parent)?.next().transpose()?.is_some();
        let root = parent.join(format!(".rayu-export-{}.part", uuid::Uuid::new_v4()));
        fs::create_dir(&root)?;
        Ok(Self {
            parent,
            root,
            subfolder,
        })
    }

    pub(super) fn root(&self) -> &Path {
        &self.root
    }

    pub(super) fn create(&self, relative: &str) -> Result<File> {
        ensure!(
            relative
                .split('/')
                .all(|s| !s.is_empty() && s != "." && s != ".." && !s.contains(['\\', ':'])),
            "Недопустимое имя файла."
        );
        let path = self.root.join(relative);
        ensure!(protected::directory(&self.root)? && path.starts_with(&self.root));
        if let Some(dir) = path.parent() {
            if !protected::directory(dir)? {
                fs::create_dir(dir)?;
            }
        }
        Ok(File::create_new(path)?)
    }

    fn publish(mut self) -> Result<PathBuf> {
        ensure!(protected::directory(&self.root)? && self.root.canonicalize()? == self.root);
        // A pre-existing custom folder belongs to the user. Never replace it
        // or a new file added by another program while we were working.
        if !self.subfolder
            && fs::read_dir(&self.parent)?.all(|r| r.is_ok_and(|e| e.path() == self.root))
        {
            let files = fs::read_dir(&self.root)?.collect::<io::Result<Vec<_>>>()?;
            let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
            for file in files {
                let src = file.path();
                let dest = self.parent.join(file.file_name());
                let result = if dest.try_exists()? {
                    Err(io::ErrorKind::AlreadyExists.into())
                } else {
                    fs::rename(&src, &dest)
                };
                if let Err(error) = result {
                    for (dest, src) in moved.into_iter().rev() {
                        let _ = fs::rename(dest, src);
                    }
                    return Err(error.into());
                }
                moved.push((dest, src));
            }
            return Ok(self.parent.clone());
        }
        let base = format!("ChatExport_{}", chrono::Local::now().date_naive());
        for n in 0..10000 {
            let name = if n == 0 {
                base.clone()
            } else {
                format!("{base} ({n})")
            };
            let path = self.parent.join(&name);
            if path.try_exists()? {
                continue;
            }
            match fs::rename(&self.root, &path) {
                Ok(()) => {
                    self.root.clear();
                    return Ok(path);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        anyhow::bail!("Не удалось выбрать свободное имя папки.")
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if self.root.parent() == Some(self.parent.as_path())
            && self
                .root
                .file_name()
                .is_some_and(|v| v.to_string_lossy().starts_with(".rayu-export-"))
            && protected::directory(&self.root).unwrap_or(false)
            && self.root.canonicalize().ok().as_ref() == Some(&self.root)
        {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}

pub(super) struct Writer {
    json: Option<BufWriter<File>>,
    html: Option<Html>,
    pub stage: Stage,
    messages: usize,
}

impl Writer {
    pub fn new(job: &Job) -> Result<Self> {
        job.control.check()?;
        let stage = Stage::new(job).context("Не удалось создать папку для экспорта")?;
        let html = if job.options.format != Format::Json {
            Some(Html::new(&stage, &job.dialog.title, job.dialog.account)?)
        } else {
            None
        };
        let mut json = None;
        if job.options.format != Format::Html {
            let mut out = BufWriter::new(stage.create("result.json")?);
            out.write_all(b"{\n")?;
            if job.dialog.chat != job.dialog.account {
                writeln!(
                    out,
                    " \"name\": {},",
                    serde_json::to_string(&job.dialog.title)?
                )?;
            }
            let bare = crate::ayu::filters::ayu_id(job.dialog.chat).unsigned_abs();
            write!(
                out,
                " \"type\": {},\n \"id\": {},\n \"messages\": [",
                serde_json::to_string(job.dialog.kind)?,
                bare
            )?;
            json = Some(out);
        }
        Ok(Self {
            stage,
            json,
            html,
            messages: 0,
        })
    }
    pub fn append(&mut self, job: &Job, record: &Record) -> Result<()> {
        job.control.check()?;
        if let Some(json) = &mut self.json {
            json.write_all(if self.messages == 0 {
                b"\n  "
            } else {
                b",\n  "
            })?;
            serde_json::to_writer(&mut *json, &record.value)?;
        }
        if let Some(html) = &mut self.html {
            html.push(&self.stage, record)?;
        }
        self.messages += 1;
        job.control.update(|p| p.messages = self.messages);
        Ok(())
    }
    pub fn finish(mut self, job: &Job) -> Result<Done> {
        if let Some(mut json) = self.json.take() {
            json.write_all(b"\n ]\n}\n")?;
            json.flush()?;
            json.get_ref().sync_all()?;
        }
        if let Some(html) = self.html.take() {
            html.finish()?;
        }
        job.control.check()?;
        let progress = job.control.snapshot();
        Ok(Done {
            path: self.stage.publish()?,
            messages: self.messages,
            files: progress.files,
            bytes: progress.bytes,
        })
    }
}
