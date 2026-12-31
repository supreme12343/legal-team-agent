//! Legal Team Agent: reviewer / risk / summarizer roles over contract text.
//! Deterministic keyword rules, offline, std-only. NOT legal advice.

use std::env;
use std::fs;
use std::process::ExitCode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Severity {
    Low,
    Medium,
    High,
}

impl Severity {
    fn label(self) -> &'static str {
        match self {
            Severity::Low => "LOW",
            Severity::Medium => "MEDIUM",
            Severity::High => "HIGH",
        }
    }
    fn points(self) -> u32 {
        match self {
            Severity::Low => 1,
            Severity::Medium => 3,
            Severity::High => 7,
        }
    }
}

#[derive(Debug, Clone)]
struct Clause {
    index: usize,
    heading: String,
    text: String,
}

#[derive(Debug, Clone)]
struct Finding {
    clause_index: usize,
    category: &'static str,
    severity: Severity,
    evidence: String,
    advice: &'static str,
}

struct Rule {
    category: &'static str,
    severity: Severity,
    patterns: &'static [&'static str],
    advice: &'static str,
}

const RULES: &[Rule] = &[
    Rule {
        category: "Unlimited liability",
        severity: Severity::High,
        patterns: &["unlimited liability", "liable for all", "without limitation", "no cap on liability"],
        advice: "Ask for a liability cap (e.g. fees paid in prior 12 months).",
    },
    Rule {
        category: "Liability / damages",
        severity: Severity::Medium,
        patterns: &["liability", "liable", "consequential damages", "indirect damages"],
        advice: "Check who bears damages and whether indirect loss is excluded.",
    },
    Rule {
        category: "Indemnity",
        severity: Severity::High,
        patterns: &["indemnify", "indemnification", "hold harmless"],
        advice: "Indemnities shift third-party costs to you; narrow scope and add a cap.",
    },
    Rule {
        category: "Auto-renewal",
        severity: Severity::High,
        patterns: &["automatically renew", "auto-renew", "automatic renewal", "renews automatically"],
        advice: "Diary the cancellation deadline; ask for renewal reminders/opt-out.",
    },
    Rule {
        category: "Termination",
        severity: Severity::Medium,
        patterns: &["terminate", "termination", "cancel with", "notice period"],
        advice: "Confirm notice period, exit fees, and what happens to your data.",
    },
    Rule {
        category: "Jurisdiction / governing law",
        severity: Severity::Medium,
        patterns: &["governing law", "jurisdiction", "courts of", "arbitration"],
        advice: "Foreign jurisdiction makes disputes expensive; prefer local law/arbitration.",
    },
    Rule {
        category: "Unilateral change",
        severity: Severity::High,
        patterns: &["may modify", "may change these terms", "sole discretion", "without notice"],
        advice: "Counterparty can change the deal; require notice and a termination right.",
    },
    Rule {
        category: "Payment / price increase",
        severity: Severity::Medium,
        patterns: &["price increase", "fees may increase", "late payment", "interest on overdue"],
        advice: "Cap annual increases and check late-payment interest.",
    },
    Rule {
        category: "IP / ownership",
        severity: Severity::Medium,
        patterns: &["intellectual property", "all rights", "perpetual licence", "perpetual license", "ownership"],
        advice: "Verify you keep ownership of your content/work product.",
    },
    Rule {
        category: "Confidentiality",
        severity: Severity::Low,
        patterns: &["confidential", "non-disclosure", "shall not disclose"],
        advice: "Normal clause; check duration and carve-outs.",
    },
    Rule {
        category: "Non-compete / exclusivity",
        severity: Severity::High,
        patterns: &["non-compete", "shall not compete", "exclusively", "exclusivity"],
        advice: "Restricts future work; limit scope, geography, and duration.",
    },
    Rule {
        category: "Warranty disclaimer",
        severity: Severity::Low,
        patterns: &["as is", "no warranty", "disclaims all warranties"],
        advice: "No quality guarantee; consider service levels instead.",
    },
];

/// Split contract text into clauses. Headings are lines like
/// "1. Term", "Section 4 - Fees", or ALL-CAPS lines; otherwise each
/// non-empty paragraph is its own clause.
fn segment(text: &str) -> Vec<Clause> {
    let mut clauses: Vec<Clause> = Vec::new();
    let mut heading = String::from("Preamble");
    let mut buf: Vec<String> = Vec::new();

    let flush = |clauses: &mut Vec<Clause>, heading: &str, buf: &mut Vec<String>| {
        let body = buf.join(" ").trim().to_string();
        if !body.is_empty() {
            clauses.push(Clause {
                index: clauses.len() + 1,
                heading: heading.to_string(),
                text: body,
            });
        }
        buf.clear();
    };

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if is_heading(line) {
            flush(&mut clauses, &heading, &mut buf);
            heading = line.to_string();
        } else {
            buf.push(line.to_string());
            // Long unheaded paragraphs: split on sentence ends later.
            if buf.join(" ").len() > 600 {
                flush(&mut clauses, &heading, &mut buf);
                heading = "Continuation".to_string();
            }
        }
    }
    flush(&mut clauses, &heading, &mut buf);
    if clauses.is_empty() && !text.trim().is_empty() {
        clauses.push(Clause {
            index: 1,
            heading: "Full text".into(),
            text: text.trim().replace('\n', " "),
        });
    }
    clauses
}

fn is_heading(line: &str) -> bool {
    if line.len() > 80 {
        return false;
    }
    let lower = line.to_lowercase();
    if lower.starts_with("section ") || lower.starts_with("article ") || lower.starts_with("clause ") {
        return true;
    }
    // "1. Term" / "2.3 Fees"
    let mut chars = line.chars();
    if chars.next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
        let rest: String = line.chars().skip_while(|c| c.is_ascii_digit() || *c == '.').collect();
        if rest.starts_with(' ') && rest.trim().chars().next().map(|c| c.is_alphabetic()).unwrap_or(false) {
            return true;
        }
    }
    // ALL CAPS heading with at least two words
    let letters: Vec<char> = line.chars().filter(|c| c.is_alphabetic()).collect();
    letters.len() > 3
        && letters.iter().all(|c| c.is_uppercase())
        && line.contains(' ')
}

fn evidence_snippet(text: &str, pattern: &str) -> String {
    let lower = text.to_lowercase();
    if let Some(pos) = lower.find(pattern) {
        let start = pos.saturating_sub(45);
        let end = (pos + pattern.len() + 45).min(text.len());
        // Snap to char boundaries.
        let start = (0..=start).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
        let end = (end..=text.len()).find(|i| text.is_char_boundary(*i)).unwrap_or(text.len());
        format!("...{}...", text[start..end].trim())
    } else {
        String::new()
    }
}

/// Reviewer role: apply every rule to every clause (one finding per
/// rule per clause, first matching pattern as evidence).
fn review(clauses: &[Clause]) -> Vec<Finding> {
    let mut findings = Vec::new();
    for clause in clauses {
        let lower = clause.text.to_lowercase();
        for rule in RULES {
            if let Some(pat) = rule.patterns.iter().find(|p| lower.contains(**p)) {
                findings.push(Finding {
                    clause_index: clause.index,
                    category: rule.category,
                    severity: rule.severity,
                    evidence: evidence_snippet(&clause.text, pat),
                    advice: rule.advice,
                });
            }
        }
    }
    findings.sort_by(|a, b| b.severity.cmp(&a.severity).then(a.clause_index.cmp(&b.clause_index)));
    findings
}

/// Risk role: aggregate score + verdict.
fn risk_score(findings: &[Finding]) -> u32 {
    findings.iter().map(|f| f.severity.points()).sum()
}

fn verdict(score: u32) -> &'static str {
    match score {
        0 => "No flagged risks (still read it yourself).",
        1..=6 => "Low risk: minor points to confirm.",
        7..=15 => "Moderate risk: negotiate the HIGH items before signing.",
        _ => "High risk: do not sign without changes / professional advice.",
    }
}

/// Summarizer role: extract parties, term, money mentions heuristically.
fn summarize(text: &str, clauses: &[Clause]) -> Vec<String> {
    let mut lines = vec![format!(
        "{} clause(s), {} words.",
        clauses.len(),
        text.split_whitespace().count()
    )];
    for key in ["between", "term of", "months", "years", "notice", "fee", "payment"] {
        for clause in clauses {
            if clause.text.to_lowercase().contains(key) {
                lines.push(format!("{}: {}", key, truncate(&clause.text, 130)));
                break;
            }
        }
    }
    lines
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        let end = (0..=max).rev().find(|i| s.is_char_boundary(*i)).unwrap_or(0);
        format!("{}...", &s[..end])
    }
}

const SAMPLE: &str = "\
SERVICE AGREEMENT
1. Parties and Term
This agreement is between Acme Cloud Ltd and the Customer for a term of 24 months from the start date.
2. Fees
The Customer shall pay the monthly fee within 14 days. Late payment accrues interest on overdue amounts, and fees may increase each year.
3. Renewal
This agreement will automatically renew for successive 12 month periods unless either party gives 90 days written notice.
4. Liability
The Customer accepts unlimited liability for all losses arising from use of the service, including consequential damages.
5. Indemnity
The Customer shall indemnify and hold harmless Acme Cloud Ltd against any third-party claims.
6. Changes
Acme Cloud Ltd may modify these terms at its sole discretion without notice.
7. Termination
Either party may terminate with 30 days notice. Early termination fees apply.
8. Governing Law
This agreement is governed by the governing law of Delaware and the courts of Delaware have exclusive jurisdiction.
9. Confidentiality
Each party shall keep confidential information secret and shall not disclose it for 3 years.
10. Warranty
The service is provided as is with no warranty of fitness for a particular purpose.
";

fn render(text: &str) -> String {
    let clauses = segment(text);
    let findings = review(&clauses);
    let score = risk_score(&findings);
    let mut out = String::new();
    out.push_str("=== Legal Team Review (mock-AI, not legal advice) ===\n\n");
    out.push_str("[Summarizer]\n");
    for l in summarize(text, &clauses) {
        out.push_str(&format!("- {l}\n"));
    }
    out.push_str("\n[Reviewer] Clauses\n");
    for c in &clauses {
        out.push_str(&format!("  {}. {} — {}\n", c.index, c.heading, truncate(&c.text, 90)));
    }
    out.push_str("\n[Risk] Findings (worst first)\n");
    if findings.is_empty() {
        out.push_str("  none\n");
    }
    for f in &findings {
        out.push_str(&format!(
            "  [{}] clause {} · {}\n      evidence: {}\n      advice: {}\n",
            f.severity.label(),
            f.clause_index,
            f.category,
            f.evidence,
            f.advice
        ));
    }
    let highs = findings.iter().filter(|f| f.severity == Severity::High).count();
    out.push_str(&format!(
        "\n[Risk] Score {score} ({highs} HIGH finding(s)). Verdict: {}\n",
        verdict(score)
    ));
    out
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let text = match args.first().map(|s| s.as_str()) {
        None => SAMPLE.to_string(),
        Some("-h") | Some("--help") => {
            println!("Usage: legal-team-agent [contract.txt]\nNo arg = built-in sample contract.");
            return ExitCode::SUCCESS;
        }
        Some(path) => match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("cannot read {path}: {e}");
                return ExitCode::FAILURE;
            }
        },
    };
    print!("{}", render(&text));
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_numbered_clauses() {
        let clauses = segment(SAMPLE);
        assert!(clauses.len() >= 8, "got {}", clauses.len());
        assert!(clauses.iter().any(|c| c.heading.contains("Renewal")));
    }

    #[test]
    fn flags_auto_renew_and_unlimited_liability_as_high() {
        let findings = review(&segment(SAMPLE));
        for cat in ["Auto-renewal", "Unlimited liability", "Indemnity"] {
            let f = findings.iter().find(|f| f.category == cat).unwrap_or_else(|| panic!("missing {cat}"));
            assert_eq!(f.severity, Severity::High, "{cat}");
            assert!(!f.evidence.is_empty());
        }
        assert!(risk_score(&findings) > 15);
    }

    #[test]
    fn clean_text_scores_low() {
        let text = "1. Hello\nBoth parties agree to be friendly and pay on time.";
        let findings = review(&segment(text));
        assert_eq!(risk_score(&findings), 0);
    }
}
