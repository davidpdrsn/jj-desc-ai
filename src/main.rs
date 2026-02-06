use anyhow::{bail, Context, Result};
use clap::Parser;
use std::io::Write;
use std::process::{Command, Stdio};

#[derive(Parser)]
#[command(name = "jj-desc-ai")]
#[command(about = "Generate Jujutsu commit messages using Claude")]
struct Args {
    /// Revset to describe (e.g., 'a' or 'a::c')
    revset: Option<String>,

    /// Describe all commits without messages
    #[arg(short = 'e', long)]
    empty: bool,
}

const PROMPT: &str = r#"Generate a commit message for the following diff.

Rules:
- Use imperative mood ("Add feature" not "Added feature")
- Maximum 72 characters
- Single line only
- Be specific but concise

Output ONLY the commit message, nothing else.

Diff:
"#;

fn main() -> Result<()> {
    let args = Args::parse();

    let base_revset = match (&args.revset, args.empty) {
        (Some(revset), false) => revset.clone(),
        (None, true) => "description(exact:\"\")".to_string(),
        (Some(revset), true) => format!("({}) & description(exact:\"\")", revset),
        (None, false) => "@".to_string(),
    };

    // Intersect with mutable() to avoid attempting to modify immutable commits
    // Exclude empty commits (no diff)
    let revset = format!("({}) & mutable() & ~empty()", base_revset);
    let change_ids = list_changes(&revset)?;

    if change_ids.is_empty() {
        println!("No commits found in revset: {}", base_revset);
        return Ok(());
    }

    // Capture operation ID before making changes for easy undo
    let op_id = get_current_operation()?;

    println!("Found {} commit(s) to describe", change_ids.len());

    // Generate messages in parallel using scoped threads
    let results: Vec<Result<(String, String)>> = std::thread::scope(|s| {
        let handles: Vec<_> = change_ids
            .iter()
            .map(|id| s.spawn(|| generate_for_commit(id)))
            .collect();

        handles
            .into_iter()
            .map(|h| h.join().expect("thread panicked"))
            .collect()
    });

    // Apply descriptions sequentially
    for result in results {
        let (change_id, message) = result?;
        describe_commit(&change_id, &message)?;
        println!("{}: {}", &change_id[..12.min(change_id.len())], message);
    }

    println!("\nTo undo all changes: jj op restore {}", op_id);

    Ok(())
}

fn get_current_operation() -> Result<String> {
    let output = Command::new("jj")
        .args(["op", "log", "--limit", "1", "--no-graph", "-T", "self.id()"])
        .output()
        .context("Failed to execute jj op log")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("jj op log failed: {}", stderr);
    }

    let op_id = String::from_utf8(output.stdout)?.trim().to_string();

    Ok(op_id)
}

fn list_changes(revset: &str) -> Result<Vec<String>> {
    let output = Command::new("jj")
        .args([
            "log",
            "-r",
            revset,
            "-T",
            "change_id ++ \"\\n\"",
            "--no-graph",
        ])
        .output()
        .context("Failed to execute jj log")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("jj log failed: {}", stderr);
    }

    let stdout = String::from_utf8(output.stdout)?;
    Ok(stdout
        .lines()
        .filter(|line| !line.is_empty())
        .map(String::from)
        .collect())
}

fn get_diff(change_id: &str) -> Result<String> {
    let output = Command::new("jj")
        .args(["diff", "-r", change_id, "--git"])
        .output()
        .context("Failed to execute jj diff")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("jj diff failed: {}", stderr);
    }

    Ok(String::from_utf8(output.stdout)?)
}

fn generate_message(diff: &str) -> Result<String> {
    if diff.trim().is_empty() {
        return Ok("Empty change".to_string());
    }

    let prompt = format!("{}{}", PROMPT, diff);

    let mut child = Command::new("claude")
        .args(["--model", "Haiku", "-p"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Failed to spawn claude CLI")?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(prompt.as_bytes())
            .context("Failed to write to claude stdin")?;
    }

    let output = child
        .wait_with_output()
        .context("Failed to wait for claude")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("claude CLI failed: {}", stderr);
    }

    let message = String::from_utf8(output.stdout)?
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();

    Ok(message)
}

fn describe_commit(change_id: &str, message: &str) -> Result<()> {
    let output = Command::new("jj")
        .args(["describe", "-r", change_id, "-m", message])
        .output()
        .context("Failed to execute jj describe")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("jj describe failed: {}", stderr);
    }

    Ok(())
}

fn generate_for_commit(change_id: &str) -> Result<(String, String)> {
    let diff = get_diff(change_id)?;
    let message = generate_message(&diff)?;
    Ok((change_id.to_string(), message))
}
