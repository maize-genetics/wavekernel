use super::execute::{Input, Result};
use std::{
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
};
use wavekernel::cpu::CigarRun;

struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn temporary(path: &Path) -> io::Result<(Temporary, File)> {
    match path.symlink_metadata() {
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "destination exists",
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    for i in 0..100 {
        let name = path.with_file_name(format!(".wavekernel-{}-{i}.tmp", std::process::id()));
        if name == path {
            continue;
        }
        match File::create_new(&name) {
            Ok(file) => return Ok((Temporary(name), file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("cannot create temporary sibling"))
}

pub(super) fn publish(
    dest: Option<&Path>,
    write: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<()> {
    let Some(path) = dest else {
        let mut out = BufWriter::new(io::stdout().lock());
        write(&mut out)?;
        return Ok(out.flush()?);
    };
    let context = |e| format!("{}: {e}", path.display());
    let (temp, file) = temporary(path).map_err(context)?;
    let mut out = BufWriter::new(file);
    write(&mut out)?;
    out.flush().map_err(context)?;
    out.get_ref().sync_all().map_err(context)?;
    drop(out);
    // Unlike rename, linking cannot replace a destination created mid-run.
    fs::hard_link(&temp.0, path).map_err(context)?;
    Ok(())
}

pub(super) fn header(out: &mut dyn Write, cigar: bool) -> io::Result<()> {
    let extra = if cigar { "\tcigar" } else { "" };
    writeln!(
        out,
        "pair_id\tquery_id\treference_id\tquery_len\treference_len\tcost\tquery_end\treference_end{extra}"
    )
}

pub(super) fn row(
    out: &mut dyn Write,
    input: &Input,
    cost: u32,
    runs: Option<&[CigarRun]>,
) -> io::Result<()> {
    let (q, r) = (&input.query, &input.reference);
    let (m, n) = (q.bases.len(), r.bases.len());
    write!(
        out,
        "{}\t{}\t{}\t{m}\t{n}\t{cost}\t{m}\t{n}",
        input.id, q.id, r.id
    )?;
    if let Some(runs) = runs {
        write!(out, "\t")?;
        for run in runs {
            write!(out, "{run}")?;
        }
    }
    writeln!(out)
}
