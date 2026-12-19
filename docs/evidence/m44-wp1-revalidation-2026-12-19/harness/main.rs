// FPE M4.4 WP1 full-domain re-validation harness (2026-12-19) — scratch-only, NOT part of the repository.
// Adapted from the archived 2026-11-30 WP2 harness (private workbench file
// artifacts/evidence/2026-11-30-wp2-m44-exhaustive/harness/src/main.rs,
// SHA-256 e7f136edd936241291ec07ed79bcc9db7f111c4e0d7e80fa4648a37a96ec556e)
// for the deterministic pure-Rust libm rollout (libm = "=0.2.16").
//
// Evaluates the Rev 3.6 §7.5.3 numerical criterion (D1/D2) over the complete
// domain D = 0..=2^31-1 under current production libm semantics at main @ 6e01b07.
//
// Current production anchors (main @ 6e01b078b6265dc68254da143a15efe995732ace):
//   ld(st):      rust/src/aac_enc/psy.rs:1848-1859 grouped_ld / :1863-1868 grouped_ld_clamped
//                (test-path forms) and :1871-1881 grouped_ld_into / :1885-1896
//                grouped_ld_clamped_into (production path): v <= 0 -> sfb::ld_data(0.0) = -1.0,
//                else libm::log2(v as f64 / 2_147_483_648.0) / 64.0; then max(THRESHOLD_LD_FLOOR).
//   floor:       rust/src/aac_enc/sfb.rs:181 THRESHOLD_LD_FLOOR = -0.515625 = -33/64
//                (asserted equal -33.0/64.0 at sfb.rs:776).
//   ld_to_e(ld): two current-libm formulations are evaluated, plus the historical helper:
//     libm-exp2-stored (PRIMARY): libm::exp2(64.0 * ld) * 2^31
//                Matches production rust/src/aac_enc/ld_float.rs:92-101 inv_ld_f
//                (libm::exp2(64.0 * ld)), whose Q31-fraction result reaches stored LSB by the
//                exact power-of-two scaling of docs/fpe/05 §1.4 (v_st = v_f * 2^31); the
//                NEG_LIM clamp (ld <= -31/64 -> 0) is a Q31 representability artifact NOT part
//                of the Rev 3.6 comparison device (anchors st=0 -> 0.25, st=1 -> 1.0).
//     libm-exp2-arg31 (libm direct substitution): libm::exp2(ld * 64.0 + 31.0)
//                Literal libm replacement of powf in the historical comparison expression
//                rust/src/aac_enc/fpe/tests/audit.rs:37-42 and psy.rs:1935-1941.
//     powf-arg31 (COMPARISON): 2f64.powf(ld * 64.0 + 31.0)
//                The unchanged historical test-helper expression (platform powf) with the
//                current production libm::log2 forward.
//     hist-stdlib-powf (historical sanity check): (st as f64 / 2^31).log2() / 64.0 and
//                2f64.powf(ld * 64.0 + 31.0), matching the archived WP2 harness arithmetic.
//   recovery:    Rust f64::round (round-half-away-from-zero), same convention as
//                rust/src/aac_enc/fpe/output.rs:657-671 fraction_to_stored.
//
// Criterion (Rev 3.6 §7.5.3, owner decisions D1/D2):
//   st >= 1 : |ld_to_e(ld(st)) - st| <= 2^-16 stored LSB  (cap violation -> STOP, exit 5)
//   st == 0 : ld_to_e(ld(0)) == 0.25 exactly, |...| == 0.25 exactly, round == 0 (mismatch -> STOP, exit 6)
//   every st: round(ld_to_e(ld(st))) == st (failure -> STOP, exit 3)
// Full-domain method: 2048 fixed disjoint chunks of 2^20 values; per-chunk records;
// coverage re-validated by re-parsing the written chunks.txt from disk (exit 4 on invalid).
// summary.json contains ONLY deterministic fields (no timestamps/durations); timing goes to stdout/time.log.
use std::env;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::process::ExitCode;

const TWO31: f64 = 2_147_483_648.0; // 2^31, production divisor (psy.rs:1878/1892)
const LD_FLOOR: f64 = -0.515625; // -33/64 (sfb.rs:181)
const CAP_GE1: f64 = 1.52587890625e-5; // 2^-16 stored LSB (Rev 3.6 §7.5.3(a))
const DOMAIN_LAST: i64 = 2_147_483_647; // 2^31 - 1 = i32::MAX (thresholds.rs MAX_Q31)

#[derive(Clone, Copy, PartialEq, Eq)]
enum Variant {
    LibmExp2Stored,
    LibmExp2Arg31,
    PowfArg31,
    HistStdlibPowf,
}

impl Variant {
    fn parse(s: &str) -> Option<Self> {
        match s {
            "libm-exp2-stored" => Some(Self::LibmExp2Stored),
            "libm-exp2-arg31" => Some(Self::LibmExp2Arg31),
            "powf-arg31" => Some(Self::PowfArg31),
            "hist-stdlib-powf" => Some(Self::HistStdlibPowf),
            _ => None,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::LibmExp2Stored => "libm-exp2-stored",
            Self::LibmExp2Arg31 => "libm-exp2-arg31",
            Self::PowfArg31 => "powf-arg31",
            Self::HistStdlibPowf => "hist-stdlib-powf",
        }
    }
    fn forward(self) -> &'static str {
        match self {
            Self::HistStdlibPowf => "(st as f64 / 2^31).log2() / 64.0 (platform std log2, historical)",
            _ => "libm::log2(st as f64 / 2^31) / 64.0",
        }
    }
    fn inverse(self) -> &'static str {
        match self {
            Self::LibmExp2Stored => "libm::exp2(64.0 * ld) * 2^31 (production inv_ld_f exp2 law + exact stored scaling)",
            Self::LibmExp2Arg31 => "libm::exp2(ld * 64.0 + 31.0) (direct libm substitution in archived comparison expression)",
            Self::PowfArg31 => "2f64.powf(ld * 64.0 + 31.0) (historical test-helper platform powf expression)",
            Self::HistStdlibPowf => "2f64.powf(ld * 64.0 + 31.0) (historical archived harness)",
        }
    }
}

#[inline(always)]
fn ld(st: i64, variant: Variant) -> f64 {
    // production grouped_ld + grouped_ld_clamped for st in D (only st = 0 takes the sentinel path)
    if st <= 0 {
        LD_FLOOR // ld_data(0.0) = -1.0 (sfb.rs:183-189), max(-1.0, -33/64) = -33/64
    } else {
        match variant {
            Variant::HistStdlibPowf => (st as f64 / TWO31).log2() / 64.0,
            _ => libm::log2(st as f64 / TWO31) / 64.0,
        }
    }
    .max(LD_FLOOR)
}

#[inline(always)]
fn ld_to_e(ld: f64, variant: Variant) -> f64 {
    match variant {
        Variant::LibmExp2Stored => libm::exp2(64.0 * ld) * TWO31,
        Variant::LibmExp2Arg31 => libm::exp2(ld * 64.0 + 31.0),
        Variant::PowfArg31 | Variant::HistStdlibPowf => 2.0f64.powf(ld * 64.0 + 31.0),
    }
}

fn fmt_e(x: f64) -> String {
    format!("{:.17e}", x)
}

struct ChunkStat {
    start: i64,
    end: i64, // exclusive
    failures: u64,
    violations: u64,
    max_ge1: f64,
    argmax_ge1: i64,
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    let mut outdir: Option<String> = None;
    let mut smoke = false;
    let mut variant = Variant::LibmExp2Stored;
    for a in &args[1..] {
        if let Some(v) = a.strip_prefix("--out=") {
            outdir = Some(v.to_string());
        } else if let Some(v) = a.strip_prefix("--variant=") {
            variant = match Variant::parse(v) {
                Some(x) => x,
                None => {
                    eprintln!("unknown --variant={v}");
                    return ExitCode::from(2);
                }
            };
        } else if a == "--smoke" {
            smoke = true;
        }
    }
    let outdir = match outdir {
        Some(d) => d,
        None => {
            eprintln!("usage: m4_4_wp1_reval --out=DIR [--variant=NAME] [--smoke]");
            eprintln!("variants: libm-exp2-stored (default/primary), libm-exp2-arg31, powf-arg31, hist-stdlib-powf");
            return ExitCode::from(2);
        }
    };

    // Domain and chunking: full domain 2^31 values in 2048 fixed chunks of 2^20;
    // smoke mode covers 0..=2^22-1 in 16 chunks of 2^18 (self-test only, not evidence).
    let (domain_last, chunk_size): (i64, i64) = if smoke {
        ((1 << 22) - 1, 1 << 18)
    } else {
        (DOMAIN_LAST, 1 << 20)
    };
    let n_chunks = (domain_last + 1) / chunk_size;

    std::fs::create_dir_all(&outdir).expect("create outdir");
    let chunks_path = format!("{}/chunks.txt", outdir);
    let summary_path = format!("{}/summary.json", outdir);

    let t_start = std::time::Instant::now();
    let mut stats: Vec<ChunkStat> = Vec::with_capacity(n_chunks as usize);
    let mut first_failure: Option<(i64, f64)> = None; // (st, e)
    let mut first_violation: Option<(i64, f64)> = None;
    let mut zero_mismatch: Option<String> = None;

    'outer: for c in 0..n_chunks {
        let start = c * chunk_size;
        let end = start + chunk_size;
        let mut s = ChunkStat {
            start,
            end,
            failures: 0,
            violations: 0,
            max_ge1: -1.0,
            argmax_ge1: -1,
        };
        for st in start..end {
            let e = ld_to_e(ld(st, variant), variant);
            let aerr = (e - st as f64).abs();
            let r = e.round() as i64;
            if r != st {
                s.failures += 1;
                if first_failure.is_none() {
                    first_failure = Some((st, e));
                    break 'outer;
                }
            }
            if st == 0 {
                // Exact floor-case contract (Rev 3.6 §7.5.3(a)): e == 0.25, err == 0.25, round == 0.
                if e != 0.25 || aerr != 0.25 || r != 0 {
                    zero_mismatch = Some(format!(
                        "st=0: e={} aerr={} recovered={}",
                        fmt_e(e),
                        fmt_e(aerr),
                        r
                    ));
                    break 'outer;
                }
            } else {
                if aerr > s.max_ge1 {
                    s.max_ge1 = aerr;
                    s.argmax_ge1 = st;
                }
                if aerr > CAP_GE1 {
                    s.violations += 1;
                    if first_violation.is_none() {
                        first_violation = Some((st, aerr));
                        break 'outer;
                    }
                }
            }
        }
        stats.push(s);
    }
    let aborted = first_failure.is_some() || first_violation.is_some() || zero_mismatch.is_some();

    // Write per-chunk records in chunk order (deterministic).
    {
        let f = File::create(&chunks_path).expect("create chunks.txt");
        let mut w = BufWriter::new(f);
        for (i, s) in stats.iter().enumerate() {
            writeln!(
                w,
                "chunk={} start={} end={} count={} failures={} violations={} max_ge1={} argmax_ge1={}",
                i,
                s.start,
                s.end,
                s.end - s.start,
                s.failures,
                s.violations,
                fmt_e(if s.max_ge1 < 0.0 { 0.0 } else { s.max_ge1 }),
                s.argmax_ge1
            )
            .expect("write chunk");
        }
        w.flush().expect("flush chunks.txt");
    }

    // Coverage validation: re-parse the written chunks.txt from disk (independent of the loop above).
    let mut cov_valid = false;
    let mut cov_detail = String::new();
    {
        let f = File::open(&chunks_path).expect("reopen chunks.txt");
        let r = BufReader::new(f);
        let mut expect_start: i64 = 0;
        let mut total: i64 = 0;
        let mut nrec: i64 = 0;
        let mut ok = true;
        let mut fail_sum: u64 = 0;
        for (i, line) in r.lines().enumerate() {
            let line = line.expect("read chunk line");
            // chunk=i start=S end=E count=C failures=F violations=V max_ge1=M argmax_ge1=A
            let p: Vec<&str> = line.split_whitespace().collect();
            if p.len() != 8 {
                ok = false;
                cov_detail = format!("line {}: {} fields", i, p.len());
                break;
            }
            let num = |s: &str| -> Option<i64> { s.split('=').nth(1)?.parse().ok() };
            let ci = num(p[0]);
            let stt = num(p[1]);
            let en = num(p[2]);
            let co = num(p[3]);
            let fa: u64 = p[4]
                .split('=')
                .nth(1)
                .and_then(|s| s.parse().ok())
                .unwrap_or(u64::MAX);
            if ci != Some(i as i64) || stt != Some(expect_start) || en.is_none() || co.is_none() {
                ok = false;
                cov_detail = format!("line {}: grid/contiguity mismatch", i);
                break;
            }
            let (en, co) = (en.unwrap(), co.unwrap());
            if en - stt.unwrap() != chunk_size || co != chunk_size {
                ok = false;
                cov_detail = format!("line {}: size mismatch", i);
                break;
            }
            fail_sum += fa;
            total += co;
            expect_start = en;
            nrec += 1;
        }
        if ok && nrec == n_chunks && total == domain_last + 1 && expect_start == domain_last + 1 {
            cov_valid = true;
            cov_detail = format!("records={} sum={}", nrec, total);
        } else if ok {
            cov_detail = format!(
                "records={} (expect {}) sum={} (expect {})",
                nrec,
                n_chunks,
                total,
                domain_last + 1
            );
        }
        let _ = fail_sum;
    }

    // Aggregate deterministically in chunk order (strictly-greater, first occurrence wins).
    let mut total_evaluated: i64 = 0;
    let mut total_failures: u64 = 0;
    let mut total_violations: u64 = 0;
    let mut gmax: f64 = -1.0;
    let mut garg: i64 = -1;
    for s in &stats {
        total_evaluated += s.end - s.start;
        total_failures += s.failures;
        total_violations += s.violations;
        if s.max_ge1 > gmax {
            gmax = s.max_ge1;
            garg = s.argmax_ge1;
        }
    }
    if gmax < 0.0 {
        gmax = 0.0;
    }

    // Phase 2 (success path only): exact recount of values attaining the global max (f64 ==).
    let mut attainers: u64 = 0;
    if !aborted && garg >= 0 {
        for st in 1..=domain_last {
            let e = ld_to_e(ld(st, variant), variant);
            if (e - st as f64).abs() == gmax {
                attainers += 1;
            }
        }
    }

    // Boundary probes (deterministic set): recovery + cap each.
    let mut probes: Vec<String> = Vec::new();
    let mut probes_ok = true;
    {
        let mut set: Vec<i64> = vec![0, 1, 1535, 1536, 1537, DOMAIN_LAST];
        for k in 1..=31 {
            let b: i64 = 1 << k;
            for d in [-1, 0, 1] {
                let v = b + d;
                if v >= 0 && v <= DOMAIN_LAST {
                    set.push(v);
                }
            }
        }
        set.sort_unstable();
        set.dedup();
        for st in set {
            let lv = ld(st, variant);
            let e = ld_to_e(lv, variant);
            let r = e.round() as i64;
            let aerr = (e - st as f64).abs();
            let ok = if st == 0 {
                r == 0 && e == 0.25 && aerr == 0.25
            } else {
                r == st && aerr <= CAP_GE1
            };
            probes_ok &= ok;
            probes.push(format!(
                "      {{\"st\": {}, \"ld\": \"{}\", \"e\": \"{}\", \"recovered\": {}, \"abs_err_lsb\": \"{}\", \"ok\": {}}}",
                st,
                fmt_e(lv),
                fmt_e(e),
                r,
                fmt_e(aerr),
                ok
            ));
        }
    }
    let probes_all_ok = !aborted && cov_valid && probes_ok;

    // summary.json: deterministic fields ONLY (no timestamps, durations, hostname).
    {
        let f = File::create(&summary_path).expect("create summary.json");
        let mut w = BufWriter::new(f);
        writeln!(w, "{{").unwrap();
        writeln!(w, "  \"tool\": \"m4_4_wp1_reval\",").unwrap();
        writeln!(w, "  \"variant\": \"{}\",", variant.name()).unwrap();
        writeln!(w, "  \"forward_semantics\": \"{}\",", variant.forward()).unwrap();
        writeln!(w, "  \"inverse_semantics\": \"{}\",", variant.inverse()).unwrap();
        writeln!(w, "  \"smoke\": {},", smoke).unwrap();
        writeln!(
            w,
            "  \"criterion\": \"Rev3.6 S7.5.3 (D1/D2): |ld_to_e(ld(st))-st| <= 2^-16 LSB for st>=1; st=0 exact 0.25; round recovery for all D\","
        )
        .unwrap();
        writeln!(w, "  \"cap_ge1_lsb\": \"1.52587890625000000e-5\",").unwrap();
        writeln!(w, "  \"domain_first\": 0,").unwrap();
        writeln!(w, "  \"domain_last\": {},", domain_last).unwrap();
        writeln!(w, "  \"domain_values\": {},", domain_last + 1).unwrap();
        writeln!(w, "  \"chunk_size\": {},", chunk_size).unwrap();
        writeln!(w, "  \"n_chunks\": {},", n_chunks).unwrap();
        writeln!(w, "  \"total_evaluated\": {},", total_evaluated).unwrap();
        writeln!(w, "  \"total_failures\": {},", total_failures).unwrap();
        writeln!(w, "  \"total_violations\": {},", total_violations).unwrap();
        writeln!(w, "  \"aborted\": {},", aborted).unwrap();
        writeln!(w, "  \"max_abs_err_ge1_lsb\": \"{}\",", fmt_e(gmax)).unwrap();
        writeln!(w, "  \"max_abs_err_ge1_argmax\": {},", garg).unwrap();
        writeln!(w, "  \"max_abs_err_ge1_attainers\": {},", attainers).unwrap();
        // st=0 dominates the inclusive maximum (0.25 > any st>=1 error); report both.
        let incl_max = if !aborted { 0.25f64 } else { gmax.max(0.0) };
        writeln!(w, "  \"max_abs_err_incl_zero_lsb\": \"{}\",", fmt_e(incl_max)).unwrap();
        writeln!(w, "  \"max_abs_err_incl_zero_argmax\": 0,").unwrap();
        let e0 = ld_to_e(ld(0, variant), variant);
        writeln!(
            w,
            "  \"zero_case\": {{\"st\": 0, \"ld\": \"{}\", \"e\": \"{}\", \"recovered\": {}, \"abs_err_lsb\": \"{}\"}},",
            fmt_e(ld(0, variant)),
            fmt_e(e0),
            e0.round() as i64,
            fmt_e((e0 - 0.0).abs())
        )
        .unwrap();
        writeln!(
            w,
            "  \"coverage_validation\": \"{}\",",
            if cov_valid { "VALID" } else { "INVALID" }
        )
        .unwrap();
        writeln!(w, "  \"coverage_detail\": \"{}\",", cov_detail).unwrap();
        writeln!(w, "  \"boundary_probes_all_ok\": {},", probes_all_ok).unwrap();
        writeln!(w, "  \"boundary_probes\": [").unwrap();
        for (i, p) in probes.iter().enumerate() {
            if i + 1 == probes.len() {
                writeln!(w, "{}\n  ],", p).unwrap();
            } else {
                writeln!(w, "{},", p).unwrap();
            }
        }
        // calibration anchors
        let e1536 = ld_to_e(ld(1536, variant), variant);
        let emax = ld_to_e(ld(DOMAIN_LAST, variant), variant);
        writeln!(
            w,
            "  \"calibration\": {{\"st1536_e\": \"{}\", \"st1536_err\": \"{}\", \"stmax_err\": \"{}\"}}",
            fmt_e(e1536),
            fmt_e((e1536 - 1536.0).abs()),
            fmt_e((emax - DOMAIN_LAST as f64).abs())
        )
        .unwrap();
        writeln!(w, "}}").unwrap();
        w.flush().expect("flush summary.json");
    }

    let dt = t_start.elapsed();
    if let Some((st, e)) = first_failure {
        println!(
            "STOP recovery failure at st={} e={} round={} (expect {})",
            st,
            fmt_e(e),
            e.round() as i64,
            st
        );
        println!(
            "evaluated={} failures={} coverage={} elapsed={:?}",
            total_evaluated,
            total_failures,
            if cov_valid { "VALID" } else { "INVALID" },
            dt
        );
        return ExitCode::from(3);
    }
    if let Some((st, a)) = first_violation {
        println!(
            "STOP cap violation at st={} abs_err={} > 2^-16",
            st,
            fmt_e(a)
        );
        println!(
            "evaluated={} violations={} coverage={} elapsed={:?}",
            total_evaluated,
            total_violations,
            if cov_valid { "VALID" } else { "INVALID" },
            dt
        );
        return ExitCode::from(5);
    }
    if let Some(m) = zero_mismatch {
        println!("STOP zero-case mismatch: {}", m);
        return ExitCode::from(6);
    }
    if !cov_valid {
        println!("STOP coverage INVALID: {}", cov_detail);
        return ExitCode::from(4);
    }
    println!(
        "complete: variant={} evaluated={} failures=0 violations=0 coverage=VALID({}) max_ge1={} at st={} (attainers={}) incl_zero_max=2.50000000000000000e-1 at st=0 elapsed={:?}",
        variant.name(), total_evaluated, cov_detail, fmt_e(gmax), garg, attainers, dt
    );
    ExitCode::from(0)
}
