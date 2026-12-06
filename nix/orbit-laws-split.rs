#![forbid(unsafe_code)]
//! Materialize four independent Bend verdict inputs from Orbit's law and proof sources.

use std::path::Path;
use std::process::Command;
use std::{env, fs, io, time::Instant};

const GROUPS: [&str; 4] = ["core", "step", "view", "lease"];
const LAW_CUTS: [&str; 3] = ["type Move ", "type Act ", "def reply("];
const PROOF_CUTS: [&str; 3] = [
    "def outside_kept(",
    "def unordered_kept(",
    "def disordered_kept(",
];
const LAWS: [&str; 4] = [
    "vertical_nothing_resolves_while_held admission_answers_are_accounted
     management_answers_are_accounted revision_next_is_ahead
     status_prompt_marks_end_foreground_drops",
    "lifecycle_follows_its_contracts",
    "requests_and_view_follow_their_contracts",
    "management_follows_its_contract",
];

fn cut<'a>(source: &'a str, starts: [&str; 3]) -> io::Result<[&'a str; 4]> {
    let mut offsets = vec![0];
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        if let Some(i) = starts.iter().position(|start| line.starts_with(start)) {
            if offset == 0 || offsets.len() != i + 1 {
                return Err(io::Error::other(format!("unexpected declaration: {line}")));
            }
            offsets.push(offset);
        }
        offset += line.len();
    }
    let [_, a, b, c] = offsets[..] else {
        return Err(io::Error::other("missing partition declaration"));
    };
    Ok([&source[..a], &source[a..b], &source[b..c], &source[c..]])
}

fn header(source: &str) -> (&str, &str) {
    let imports = source
        .split_inclusive('\n')
        .take_while(|line| keyword(line) == "import");
    source.split_at(imports.map(str::len).sum())
}

fn keyword(line: &str) -> &str {
    line.split(char::is_whitespace).next().unwrap_or("")
}

fn without_laws(piece: &str) -> String {
    let mut keep = true;
    piece
        .split_inclusive('\n')
        .filter(|line| {
            match keyword(line) {
                "law" => keep = false,
                "def" | "type" => keep = true,
                _ => {}
            }
            keep
        })
        .collect()
}

fn partition(laws: &str, proof: &str) -> io::Result<[(String, String); 4]> {
    let (law_imports, law_body) = header(laws);
    let (proof_imports, proof_body) = header(proof);
    let unsupported = |line: &str| match keyword(line.trim_start()) {
        "import" | "@unsafe" => true,
        "law" => keyword(line) != "law",
        _ => false,
    };
    if law_body.lines().chain(proof_body.lines()).any(unsupported) {
        return Err(io::Error::other("unsupported declaration layout"));
    }
    let law_pieces = cut(law_body, LAW_CUTS)?;
    let proof_pieces = cut(proof_body, PROOF_CUTS)?;
    let helpers = law_pieces.map(without_laws);
    let slices = std::array::from_fn(|i| {
        let mut laws = law_imports.to_owned();
        // Only core and step helpers are shared across slices under Laws.
        laws.extend(helpers[..i.min(2)].iter().map(String::as_str));
        laws.push_str(law_pieces[i]);
        let mut proof: String = proof_imports
            .split_inclusive('\n')
            .filter(|line| {
                let path = line.split_ascii_whitespace().nth(1).unwrap_or("");
                !["step", "view", "lease"]
                    .iter()
                    .any(|&group| group != GROUPS[i] && path == format!("./proof/{group}.bend"))
            })
            .collect();
        proof.push_str(proof_pieces[i]);
        (laws, proof)
    });
    verify(law_body, proof_body, &slices)?;
    Ok(slices)
}

fn verify(law_body: &str, proof_body: &str, slices: &[(String, String); 4]) -> io::Result<()> {
    let helpers = cut(law_body, LAW_CUTS)?.map(without_laws);
    let mut owned_laws = [""; 4];
    for (i, (laws, _)) in slices.iter().enumerate() {
        let (_, body) = header(laws);
        let names = body
            .lines()
            .filter(|line| keyword(line) == "law")
            .map(|line| {
                line[3..]
                    .trim_start()
                    .split([':', ' ', '\t'])
                    .next()
                    .unwrap_or("")
            });
        if !names.eq(LAWS[i].split_ascii_whitespace()) {
            return Err(io::Error::other(
                GROUPS[i].to_owned() + ": wrong law coverage",
            ));
        }
        let prefix: String = (0..i.min(2)).map(|j| helpers[j].as_str()).collect();
        let Some(owned) = body.strip_prefix(&prefix) else {
            return Err(io::Error::other("partition changed shared law helpers"));
        };
        owned_laws[i] = owned;
    }
    let proofs = slices.each_ref().map(|(_, proof)| header(proof).1);
    if owned_laws.concat() != law_body || proofs.concat() != proof_body {
        return Err(io::Error::other("partition changed source bytes"));
    }
    Ok(())
}

fn prepare(source: &Path, dest: &Path) -> io::Result<()> {
    let laws = fs::read_to_string(source.join("LAWS.bend"))?;
    let proof = fs::read_to_string(source.join("PROOF.bend"))?;
    for (group, (laws, proof)) in GROUPS.into_iter().zip(partition(&laws, &proof)?) {
        let dir = dest.join(group);
        for sub in ["src", "proof"] {
            fs::create_dir_all(dir.join(sub))?;
            for entry in fs::read_dir(source.join(sub))? {
                let entry = entry?;
                let to = dir.join(sub).join(entry.file_name());
                fs::write(to, fs::read(entry.path())?)?;
            }
        }
        fs::write(dir.join("LAWS.bend"), laws)?;
        fs::write(dir.join("PROOF.bend"), proof)?;
    }
    Ok(())
}

fn verdict(runner: &Path, dest: &Path) -> io::Result<()> {
    for group in GROUPS {
        let start = Instant::now();
        let out = Command::new(runner)
            .arg(dest.join(group).join("PROOF.bend"))
            .arg("--verdict")
            .output()?;
        if !passed(out.status.success(), &out.stdout, &out.stderr) {
            eprintln!(
                "{}",
                String::from_utf8_lossy(&[out.stdout, out.stderr].concat())
            );
            return Err(io::Error::other(format!("{group} verdict: {}", out.status)));
        }
        println!("{group}: ALL PROOFS CHECK ({:?})", start.elapsed());
    }
    Ok(())
}

fn passed(success: bool, stdout: &[u8], stderr: &[u8]) -> bool {
    success && stdout == b"ALL PROOFS CHECK\n" && stderr.is_empty()
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [source, dest, runner @ ..] = args.as_slice() else {
        return Err(io::Error::other("expected SOURCE DEST [BEND_PROOF_RUNNER]"));
    };
    prepare(Path::new(source), Path::new(dest))?;
    runner
        .first()
        .map_or(Ok(()), |runner| verdict(Path::new(runner), Path::new(dest)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sources() -> (String, String) {
        let mut laws = "import Base\n# UTF-8: λ\n".to_owned();
        let mut proof = "import Base\r\n".to_owned();
        for (i, group) in GROUPS.iter().enumerate() {
            if i != 0 {
                laws.push_str(&format!("{}anchor\n", LAW_CUTS[i - 1]));
                proof.push_str(&format!("import ./proof/{group}.bend as P{i}\r\n"));
            }
            for name in LAWS[i].split_ascii_whitespace() {
                laws.push_str(&format!("law {name}:\n  True{{}} # trailing  \n"));
            }
        }
        proof.push_str("\r\ndef core():\r\n  core\r\n");
        for start in PROOF_CUTS {
            proof.push_str(&format!("{start}\r\n  ) # original bytes\r\n"));
        }
        proof.pop();
        (laws, proof)
    }

    #[test]
    fn verdict_requires_exact_success() {
        let ok = b"ALL PROOFS CHECK\n";
        assert!(passed(true, ok, b""));
        assert!(!passed(false, ok, b""));
        assert!(!passed(true, ok, b"warning"));
        assert!(!passed(
            true,
            b"ALL PROOFS CHECK\nUse --verdict for mathematical validity.\n",
            b""
        ));
        assert!(!passed(true, b"ALL PROOFS CHECK", b""));
    }

    #[test]
    fn splits_only_top_level_declarations_and_rewrites_only_imports() {
        let (laws, proof) = sources();
        let mut slices = partition(&laws, &proof).unwrap();
        let (_, body) = header(&proof);
        assert_eq!(header(&slices[0].1).0, "import Base\r\n");
        assert_eq!(
            header(&slices[2].1).0,
            "import Base\r\nimport ./proof/view.bend as P2\r\n"
        );
        assert_eq!(cut(body, PROOF_CUTS).unwrap()[3], header(&slices[3].1).1);
        assert!(!slices[3].0.contains("type Act "));
        slices[3].1.push('\n');
        assert!(verify(header(&laws).1, body, &slices).is_err());
        slices[3].1.pop();
        let saved = slices[3].0.clone();
        slices[3].0 = slices[3].0.replace("λ", "x");
        assert!(verify(header(&laws).1, body, &slices).is_err());
        slices[3].0 = saved;
        slices[0].0 = slices[0].0.replace("λ", "x");
        assert!(verify(header(&laws).1, body, &slices).is_err());
    }

    #[test]
    fn refuses_missing_duplicate_unassigned_and_misplaced_laws() {
        let (laws, proof) = sources();
        let line = "law vertical_nothing_resolves_while_held:";
        for changed in [
            laws.replace(line, "# removed law"),
            laws.replace(line, &format!("{line}\n  True{{}}\n{line}")),
            laws.replace(line, "law unexpected:"),
            laws.replace(line, &format!("  {line}")),
            laws.replace("type Move ", "  type Move "),
        ] {
            assert!(partition(&changed, &proof).is_err());
        }
    }
}
