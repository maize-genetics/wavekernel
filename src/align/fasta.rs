use flate2::bufread::MultiGzDecoder;
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read},
    path::Path,
};

const MAX_HEADER: usize = 64 * 1024;

pub(super) struct Record {
    pub id: String,
    pub bases: Vec<u8>,
}

pub(super) struct Fasta<'a> {
    path: &'a Path,
    reader: Box<dyn BufRead>,
    line: Vec<u8>,
    max: usize,
}

impl<'a> Fasta<'a> {
    pub fn open(path: &'a Path, max: usize) -> Result<Self, String> {
        let context = |e| format!("{}: {e}", path.display());
        let mut input = BufReader::new(File::open(path).map_err(context)?);
        let reader: Box<dyn BufRead> = if input.fill_buf().map_err(context)?.starts_with(&[31, 139])
        {
            Box::new(BufReader::new(MultiGzDecoder::new(input)))
        } else {
            Box::new(input)
        };
        Ok(Self {
            path,
            reader,
            line: Vec::new(),
            max,
        })
    }

    // Limit the read itself, even for a compressed line without a newline.
    // Allow CRLF and one extra byte to distinguish overflow from exact EOF.
    fn read_line(&mut self, limit: usize) -> io::Result<usize> {
        self.line.clear();
        let n = self
            .reader
            .by_ref()
            .take((limit + 3) as u64)
            .read_until(b'\n', &mut self.line)?;
        if self.line.last() == Some(&b'\n') {
            self.line.pop();
            if self.line.last() == Some(&b'\r') {
                self.line.pop();
            }
        }
        Ok(n)
    }

    pub fn next(&mut self, number: u64) -> Result<Option<Record>, String> {
        let context = || format!("{}: record {number}", self.path.display());
        if self
            .read_line(MAX_HEADER)
            .map_err(|e| format!("{}: {e}", context()))?
            == 0
        {
            return if number == 1 {
                Err(format!("{}: empty FASTA", context()))
            } else {
                Ok(None)
            };
        }
        if self.line.len() > MAX_HEADER {
            return Err(format!("{}: header exceeds {MAX_HEADER} bytes", context()));
        }
        let header = self
            .line
            .strip_prefix(b">")
            .ok_or_else(|| format!("{}: expected FASTA header starting with >", context()))?;
        let id = std::str::from_utf8(header)
            .map_err(|_| format!("{}: invalid UTF-8 header", context()))?
            .split_whitespace()
            .next()
            .filter(|s| !s.chars().any(char::is_control))
            .ok_or_else(|| format!("{}: missing or invalid ID", context()))?
            .to_owned();
        let error = |e: io::Error| format!("{} ({id}): {e}", context());
        let mut bases = Vec::new();
        // Even a sequence wrapped at one base per CRLF fits. Bound empty
        // lines as well as bases; max is at most 1,000,000 by construction.
        let mut remaining = 3 * self.max + 1024;
        loop {
            match self.reader.fill_buf().map_err(&error)?.first() {
                None | Some(b'>') => break,
                _ => {}
            }
            let available = self.max - bases.len();
            let n = self.read_line(available.min(remaining)).map_err(&error)?;
            if self.line.len() > available {
                return Err(format!(
                    "{} ({id}): exceeds --max-bases {}",
                    context(),
                    self.max
                ));
            }
            remaining = remaining
                .checked_sub(n)
                .ok_or_else(|| format!("{} ({id}): too many decompressed bytes", context()))?;
            self.line.make_ascii_uppercase();
            bases.extend_from_slice(&self.line);
        }
        if bases.is_empty() {
            return Err(format!("{} ({id}): empty sequence", context()));
        }
        Ok(Some(Record { id, bases }))
    }
}
