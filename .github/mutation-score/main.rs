//! Validate one fresh, complete cargo-mutants 27.1.0 run before emitting a badge.
use serde_json::{Value, json};
use std::{collections::BTreeSet, env, fs, io::Read, path::Path};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn require(ok: bool, message: &str) -> Result<()> {
    if !ok {
        return Err(message.into());
    }
    Ok(())
}

fn read(path: &str) -> Result<Value> {
    let kind = match path {
        "plan.json" | "mutants.out/mutants.json" => '[',
        "mutants.out/outcomes.json" => '{',
        _ => return Err("unknown evidence file".into()),
    };
    require(fs::symlink_metadata(path)?.is_file(), "not a regular file")?;
    parse_evidence(fs::File::open(path)?, kind)
}

fn parse_evidence(input: impl Read, kind: char) -> Result<Value> {
    const LIMIT: u64 = 32 * 1024 * 1024;
    let mut text = String::new();
    input.take(LIMIT + 1).read_to_string(&mut text)?;
    require(text.len() as u64 <= LIMIT, "evidence file too large")?;
    let text = text.trim_start_matches([' ', '\n', '\r', '\t']);
    require(text.starts_with(kind), "wrong evidence format")?;
    Ok(text.parse::<Value>()?)
}

fn tests(log: &str, status: &str) -> BTreeSet<String> {
    log.lines()
        .filter_map(|line| {
            Some(
                line.trim_end()
                    .strip_prefix("test ")?
                    .strip_suffix(status)?
                    .to_owned(),
            )
        })
        .collect()
}

fn passed(log: &str, names: &BTreeSet<String>) -> bool {
    !names.is_empty()
        && &tests(log, " ... ok") == names
        && log.contains(&format!(
            "test result: ok. {} passed; 0 failed;",
            names.len()
        ))
}

fn check_scenario(row: &Value, log: &str, names: &BTreeSet<String>, file: &str) -> Result<usize> {
    let phases = row["phase_results"].as_array().ok_or("missing phases")?;
    let failure = json!({"Failure":101});
    let [build, rest @ ..] = phases.as_slice() else {
        return Err("missing build".into());
    };
    require(build["phase"] == "Build", "not a test build")?;
    if row["summary"] == "Unviable" {
        let diagnostic = log.lines().zip(log.lines().skip(1)).any(|(error, span)| {
            (error.starts_with("error[E") || error.starts_with("error: "))
                && span.trim_start().starts_with(&format!("--> {file}:"))
        });
        require(
            rest.is_empty() && build["process_status"] == failure && diagnostic,
            "unverified compile failure",
        )?;
        return Ok(3);
    }
    let [test] = rest else {
        return Err("missing test phase".into());
    };
    require(
        build["process_status"] == "Success" && test["phase"] == "Test",
        "build failed",
    )?;
    let status = &test["process_status"];
    match row["summary"].as_str() {
        Some("Success" | "MissedMutant") if status == "Success" && passed(log, names) => Ok(1),
        Some("CaughtMutant")
            if status == &failure
                && log.contains("test result: FAILED.")
                && tests(log, " ... FAILED").intersection(names).any(|name| {
                    log.lines().any(|line| {
                        line.contains(&format!("thread '{name}'")) && line.contains("panicked at")
                    })
                }) =>
        {
            Ok(0)
        }
        Some("Timeout")
            if status == "Timeout"
                && !log.contains("test result:")
                && !tests(log, " ...").is_disjoint(names) =>
        {
            Ok(2)
        }
        _ => Err("unrecognised outcome or ambiguous test evidence".into()),
    }
}

struct Run<'a> {
    package: &'a str,
    file: &'a str,
    names: BTreeSet<String>,
    code: i32,
}

impl Run<'_> {
    fn planned_mutants(&self, plan: &Value) -> Result<Vec<Value>> {
        let mut expected = plan.as_array().ok_or("bad plan")?.clone();
        require(
            !expected.is_empty(),
            "empty scope, check the file and filters",
        )?;
        let mut ids = BTreeSet::new();
        for m in &mut expected {
            require(
                m["package"] == self.package
                    && m["file"] == self.file
                    && m["name"]
                        .as_str()
                        .is_some_and(|s| !s.is_empty() && ids.insert(s.to_owned())),
                "duplicate or out-of-scope mutant",
            )?;
            m.as_object_mut().ok_or("bad mutant")?.remove("diff");
        }
        Ok(expected)
    }

    fn scenarios(data: &Value, size: usize) -> Result<&[Value]> {
        let complete = |key: &str| {
            data[key]
                .as_str()
                .is_some_and(|s| s.len() >= 20 && s.ends_with('Z'))
        };
        require(
            data["cargo_mutants_version"] == "27.1.0"
                && complete("start_time")
                && complete("end_time")
                && data["success"] == 0
                && data["total_mutants"] == size,
            "wrong version or incomplete run",
        )?;
        let rows = data["outcomes"].as_array().ok_or("missing outcomes")?;
        require(rows.len() == size + 1, "missing or extra scenario")?;
        let mut logs = BTreeSet::new();
        for row in rows {
            let path = Path::new(row["log_path"].as_str().ok_or("missing log")?);
            require(
                path.parent() == Some(Path::new("log"))
                    && path.extension().is_some_and(|e| e == "log")
                    && logs.insert(path),
                "missing, repeated or invalid log path",
            )?;
        }
        Ok(rows)
    }

    fn check_baseline(&self, base: &Value, log: &str) -> Result<()> {
        require(
            base["scenario"] == "Baseline"
                && base["summary"] == "Success"
                && check_scenario(base, log, &self.names, self.file)? == 1,
            "baseline did not pass",
        )?;
        for (i, phase) in base["phase_results"]
            .as_array()
            .ok_or("no phases")?
            .iter()
            .enumerate()
        {
            let args = phase["argv"].as_array().ok_or("no command")?;
            require(
                args.get(1) == Some(&json!("test"))
                    && args.contains(&json!("--locked"))
                    && args.contains(&json!("--no-run")) == (i == 0)
                    && args.iter().any(|a| {
                        a.as_str()
                            .is_some_and(|s| s.starts_with(&format!("--package={}@", self.package)))
                    }),
                "wrong package or cargo invocation",
            )?;
        }
        Ok(())
    }

    fn verify(
        &self,
        plan: &Value,
        data: &Value,
        log: impl Fn(&Value) -> Result<String>,
    ) -> Result<[usize; 4]> {
        let mut expected = self.planned_mutants(plan)?;
        let rows = Self::scenarios(data, expected.len())?;
        let base = &rows[0];
        self.check_baseline(base, &log(base)?)?;
        let mut counts = [0; 4];
        for row in &rows[1..] {
            let mutant = &row["scenario"]["Mutant"];
            let index = expected
                .iter()
                .position(|m| m == mutant)
                .ok_or("missing or repeated mutant")?;
            expected.swap_remove(index);
            require(row["summary"] != "Success", "check-only outcome")?;
            for (i, phase) in row["phase_results"]
                .as_array()
                .ok_or("no phases")?
                .iter()
                .enumerate()
            {
                require(
                    phase["argv"] == base["phase_results"][i]["argv"],
                    "inconsistent test commands",
                )?;
            }
            counts[check_scenario(row, &log(row)?, &self.names, self.file)?] += 1;
        }
        for (k, n) in ["caught", "missed", "timeout", "unviable"]
            .into_iter()
            .zip(counts)
        {
            require(data[k] == n, "outcome total mismatch")?;
        }
        let code = if counts[2] > 0 {
            3
        } else if counts[1] > 0 {
            2
        } else {
            0
        };
        require(self.code == code, "unexpected cargo-mutants exit code")?;
        Ok(counts)
    }
}

fn score([caught, missed, timeout, _]: [usize; 4]) -> String {
    let viable = caught + missed + timeout;
    if viable == 0 {
        return "N/A".into();
    }
    let tenths = (caught as u128 * 1000) / (viable as u128);
    format!("{}.{}%", tenths / 10, tenths % 10)
}

fn main() -> Result<()> {
    let preflight = fs::read_to_string("clean.log")?;
    let names = tests(&preflight, " ... ok");
    require(
        passed(&preflight, &names) && names.contains(&env::var("WITNESS")?),
        "wrong clean tests",
    )?;
    let plan = read("plan.json")?;
    require(
        plan == read("mutants.out/mutants.json")?,
        "mutants differ from preflight",
    )?;
    let data = read("mutants.out/outcomes.json")?;
    let package = env::var("PACKAGE")?;
    let file = env::var("SOURCE")?;
    let run = Run {
        package: &package,
        file: &file,
        names,
        code: env::var("MUTANT_EXIT")?.parse()?,
    };
    let counts = run.verify(&plan, &data, |row| {
        Ok(fs::read_to_string(
            Path::new("mutants.out").join(row["log_path"].as_str().ok_or("missing log")?),
        )?)
    })?;
    write_report(&data, counts, run.names.len())
}

fn write_report(data: &Value, counts: [usize; 4], tests: usize) -> Result<()> {
    let [caught, missed, timeout, unviable] = counts;
    let value = score(counts);
    let scope = env::var("SCOPE")?;
    let date = env::var("MEASURED")?;
    let badge = json!({"schemaVersion":1,"label":format!("Mutation score ({scope})"),
        "message":format!("{value} · {date}"),"color":"23297A","labelColor":"000000","style":"flat"});
    fs::write("badge.json", format!("{badge}\n"))?;
    println!(
        "**{value}** from {caught} caught, {missed} missed and {timeout} timed out. \
        Excluded for compilation errors in the mutated source · {unviable}."
    );
    println!("\nSelected tests passed in both the clean run and the baseline · {tests}.");
    println!("\n| Mutation | Outcome |\n| --- | --- |");
    for row in data["outcomes"]
        .as_array()
        .ok_or("missing scenarios")?
        .iter()
        .skip(1)
    {
        let name = row["scenario"]["Mutant"]["name"]
            .as_str()
            .ok_or("missing name")?;
        println!(
            "| `{}` | {} |",
            name.replace('|', "\\|")
                .replace('`', "'")
                .replace(['\r', '\n'], " "),
            row["summary"].as_str().ok_or("missing result")?
        );
    }
    println!(
        "\nRust mutation score v1 uses 100 × caught / (caught + missed + timed out), rounded down to one decimal place. \
        No viable mutants gives N/A. Only the named production file is in scope. No extra exclusions."
    );
    Ok(())
}

#[cfg(test)]
mod tests;
