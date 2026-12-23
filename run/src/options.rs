//! 検査ランナーのコマンドライン引数。

use std::collections::BTreeSet;
use std::path::PathBuf;

use run::Check;
use shared::{Result, require};

const USAGE: &str =
    "usage: run CHECK [--sample] [--threads N] [--ancillary DIR] [--degrees D ...] [--publish]";

pub struct Options {
    pub check: Check,
    pub sample: bool,
    pub threads: usize,
    pub ancillary: Option<PathBuf>,
    pub degrees: Option<Vec<u32>>,
    pub publish: bool,
}

impl Options {
    pub fn parse(args: impl Iterator<Item = String>) -> Result<Options> {
        let mut args = args.peekable();
        let check = args.next().and_then(|name| Check::from_name(&name)).ok_or(USAGE)?;
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        let mut options =
            Options { check, sample: false, threads, ancillary: None, degrees: None, publish: false };
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--sample" => options.sample = true,
                "--publish" => options.publish = true,
                "--threads" => {
                    let threads = args.next().and_then(|n| n.parse().ok());
                    options.threads = threads.filter(|&n| n > 0).ok_or(USAGE)?;
                }
                "--ancillary" => options.ancillary = Some(args.next().ok_or(USAGE)?.into()),
                "--degrees" => {
                    let mut degrees = Vec::new();
                    while let Some(d) = args.next_if(|a| !a.starts_with("--")) {
                        degrees.push(d.parse().ok().filter(|d| (5..=11).contains(d)).ok_or(USAGE)?);
                    }
                    require(!degrees.is_empty(), || USAGE.into())?;
                    options.degrees = Some(degrees);
                }
                _ => return Err(USAGE.into()),
            }
        }
        options.validate()?;
        Ok(options)
    }

    /// 選んだ検査で使えないオプションの組み合わせをエラーにする。
    fn validate(&self) -> Result<()> {
        let check = self.check;
        require(!self.sample || matches!(check, Check::C7_2 | Check::C10_2), || {
            format!("--sample does not apply to check {check}")
        })?;
        if check == Check::C11_2 {
            require(self.ancillary.is_some(), || format!("check {check} needs --ancillary DIR"))?;
        } else {
            require(self.ancillary.is_none(), || format!("--ancillary does not apply to check {check}"))?;
            require(self.degrees.is_none(), || format!("--degrees does not apply to check {check}"))?;
        }
        if let Some(degrees) = &self.degrees {
            let distinct: BTreeSet<_> = degrees.iter().collect();
            require(distinct.len() == degrees.len(), || "--degrees repeats a degree".into())?;
        }
        require(!(self.publish && self.partial()), || "a partial run cannot be published".into())
    }

    /// 検査の一部だけを実行するかどうか。
    pub fn partial(&self) -> bool {
        self.sample || self.degrees.is_some()
    }

    /// 記録に載せるコマンド。`--publish` は記録の置き場所だけを変えるので含めない。
    pub fn command(&self) -> Vec<String> {
        let mut command = vec!["target/release/run".to_string(), self.check.to_string()];
        if self.sample {
            command.push("--sample".into());
        }
        if matches!(self.check, Check::C7_2 | Check::C11_2) {
            command.extend(["--threads".into(), self.threads.to_string()]);
        }
        if self.ancillary.is_some() {
            command.extend(["--ancillary".into(), "ANCILLARY_DIRECTORY".into()]);
        }
        if let Some(degrees) = &self.degrees {
            command.push("--degrees".into());
            command.extend(degrees.iter().map(u32::to_string));
        }
        command
    }
}

#[cfg(test)]
mod tests {
    use super::Options;

    fn parse(line: &str) -> Result<Options, String> {
        Options::parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn options_must_apply_to_the_check() {
        for line in [
            "7.1",
            "7.2 --sample --threads 4",
            "10.2 --publish",
            "11.2 --ancillary a --publish",
            "11.2 --ancillary a --degrees 5 7",
        ] {
            assert!(parse(line).is_ok(), "{line}");
        }
        for line in [
            "",
            "7.3",
            "7.1 --sample",
            "7.1 --ancillary a",
            "7.2 --degrees 5",
            "7.2 --threads 0",
            "7.2 --sample --publish",
            "11.2",
            "11.2 --ancillary a --degrees",
            "11.2 --ancillary a --degrees 4",
            "11.2 --ancillary a --degrees 5 5",
            "11.2 --ancillary a --degrees 5 --publish",
        ] {
            assert!(parse(line).is_err(), "{line}");
        }
    }

    #[test]
    fn the_recorded_command_hides_local_choices() {
        let options = parse("11.2 --publish --ancillary /home/me/a --threads 3").unwrap();
        let expected = "target/release/run 11.2 --threads 3 --ancillary ANCILLARY_DIRECTORY";
        assert_eq!(options.command().join(" "), expected);
    }
}
