//! `proofback locate`: where in the source a PDF position comes from. Stateless: it
//! neither reads nor writes `.proofback/`.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use proofback_anchor::{Input, locate};
use proofback_model::locate::{Location, MAX_QUERY_BYTES, Query, parse_queries};
use proofback_store::{Config, Error, Project, Result};
use proofback_synctex::SyncTex;

use crate::LocateArgs;

pub fn run(start: &Path, a: &LocateArgs, quiet: bool) -> Result<u8> {
    let queries = if a.stdin {
        if a.page.is_some() || a.rect.is_some() || a.text.is_some() {
            return Err(Error::Usage(
                "--stdin reads every query from standard input; leave out --page, --rect and --text".into(),
            ));
        }
        let mut buf = String::new();
        std::io::stdin()
            .take(MAX_QUERY_BYTES as u64 + 1)
            .read_to_string(&mut buf)
            .map_err(|e| Error::Input(format!("cannot read the queries: {e}")))?;
        parse_queries(&buf).map_err(Error::Input)?
    } else {
        let page = a.page.ok_or_else(|| {
            Error::Usage("give --page with --rect or --text, or use --stdin".into())
        })?;
        let rect = a.rect.as_deref().map(parse_rect).transpose()?;
        let q = Query {
            page,
            rect,
            text: a.text.clone(),
        };
        q.validate().map_err(Error::Usage)?;
        vec![q]
    };

    // The project is only a source tree here: no configuration is read.
    let root = start
        .canonicalize()
        .map_err(|e| Error::Input(format!("{}: {e}", start.display())))?;
    let project = Project {
        root: root.clone(),
        config: Config::default(),
    };
    let (sources, skipped) = project.load_sources()?;
    if sources.is_empty() {
        return Err(Error::Input(format!(
            "no .tex files found in {}",
            root.display()
        )));
    }
    if !quiet {
        for s in skipped {
            eprintln!("warning: skipped {s}");
        }
    }
    let limits = &project.config.limits;
    let pages: Vec<u32> = queries.iter().map(|q| q.page).collect();
    let pdf_meta = std::fs::metadata(&a.pdf)
        .map_err(|e| Error::Input(format!("cannot read {}: {e}", a.pdf.display())))?;
    if !pdf_meta.is_file() {
        return Err(Error::Input(format!("{} is not a file", a.pdf.display())));
    }
    let extracted = crate::extract::extract_pages_isolated(&a.pdf, limits, &pages)?;
    let synctex = match &a.synctex {
        Some(path) => {
            let bytes = crate::commands::read_limited(path, limits.max_synctex_mb)?;
            Some(
                SyncTex::parse(bytes.as_slice(), proofback_synctex::Limits::default())
                    .map_err(|e| Error::Input(format!("{}: {e}", path.display())))?,
            )
        }
        None => None,
    };
    let texts: HashMap<u32, proofback_pdf::PageText> =
        extracted.texts.into_iter().map(|t| (t.page, t)).collect();
    let input = Input {
        round: "locate",
        annotations: &[],
        boxes: &extracted.boxes,
        texts: &texts,
        synctex: synctex.as_ref(),
        project_root: &root,
        sources: &sources,
        anonymize: false,
    };
    let results = locate(&input, &queries);
    if a.stdin {
        for r in &results {
            println!("{}", serde_json::to_string(r).expect("json"));
        }
    } else if a.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&results[0]).expect("json")
        );
    } else {
        println!("{}", human(&results[0]));
    }
    Ok(0)
}

fn human(r: &Location) -> String {
    match (&r.file, r.line, r.column, r.end_line, r.end_column) {
        (Some(f), Some(l), Some(c), Some(el), Some(ec)) => {
            let at = if el == l {
                format!("{f}:{l}:{c}-{ec}")
            } else {
                format!("{f}:{l}:{c}-{el}:{ec}")
            };
            format!("{at}  {}  ({})", r.confidence.as_str(), r.reason)
        }
        _ => format!("page only  ({})", r.reason),
    }
}

fn parse_rect(s: &str) -> Result<[f32; 4]> {
    let n: Vec<f32> = s
        .split(',')
        .map(|v| v.trim().parse::<f32>())
        .collect::<Result<_, _>>()
        .map_err(|_| Error::Usage(format!("--rect takes x0,y0,x1,y1 in PDF points, not {s:?}")))?;
    match n.as_slice() {
        [a, b, c, d] => Ok([*a, *b, *c, *d]),
        _ => Err(Error::Usage(format!(
            "--rect takes four numbers, not {s:?}"
        ))),
    }
}
