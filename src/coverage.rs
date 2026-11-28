//! The coverage log of a research: every search made, with what it asked and
//! what came of it, so that "was this already searched?" has an answer.
//!
//! One line of JSON per search, in a file of the user's research folder.

use std::{
    fmt,
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

use anyhow::Context;
use chrono::{SecondsFormat, Utc};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    cli::{Config, CoverageCommand},
    error::Error,
    familysearch::field,
    text,
};

/// What came of a search. Also the value of `--resultado`, with the same
/// names as in the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
pub enum Outcome {
    /// Everything the search found was seen.
    #[serde(rename = "lido")]
    #[value(name = "lido", help = "tudo o que a busca achou foi visto")]
    Read,
    /// There is more than what was seen: the search is still open.
    #[serde(rename = "parcial")]
    #[value(
        name = "parcial",
        help = "há mais do que foi visto: a busca continua aberta"
    )]
    Partial,
    /// The search found nothing.
    #[serde(rename = "negativo")]
    #[value(name = "negativo", help = "a busca foi feita e não achou nada")]
    Negative,
    /// The search got no answer it could use, which says nothing about what
    /// exists.
    #[serde(rename = "pendente-de-acesso")]
    #[value(
        name = "pendente-de-acesso",
        help = "a busca não teve resposta que sirva: não diz nada sobre o dado existir"
    )]
    PendingAccess,
}

impl Outcome {
    /// The outcome of a search that was answered: `seen` items starting at
    /// `offset`, out of `total`.
    #[must_use = "the outcome is only useful when recorded"]
    pub(crate) fn answered(offset: u64, seen: u64, total: u64) -> Self {
        if total == 0 {
            Self::Negative
        } else if offset == 0 && seen >= total {
            Self::Read
        } else {
            Self::Partial
        }
    }
}

/// The name the outcome has in the log.
impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.serialize(f)
    }
}

/// The kind of a search: the command that made it or, for a search made
/// outside `garimpo`, where it was made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Kind {
    #[serde(rename = "texto")]
    FullText,
    #[serde(rename = "grupo")]
    Group,
    #[serde(rename = "nomes")]
    Names,
    #[serde(rename = "registros")]
    Records,
    #[serde(rename = "catalogo")]
    Catalog,
    #[serde(rename = "catalogo-item")]
    CatalogItem,
    #[serde(rename = "waypoints")]
    Waypoints,
    #[serde(rename = "digitarq-buscar")]
    DigitarqSearch,
    #[serde(rename = "digitarq-documento")]
    DigitarqDocument,
    #[serde(rename = "digitarq-imagens")]
    DigitarqFiles,
    #[serde(rename = "digitarq-baixar")]
    DigitarqDownload,
    #[serde(rename = "digitarq-oai")]
    DigitarqOai,
    /// The archive, the site or the book of a search made outside `garimpo`,
    /// by its name.
    #[serde(untagged)]
    Elsewhere(String),
}

/// The name the kind has in the log.
impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.serialize(f)
    }
}

/// What a search asked.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Search {
    #[serde(rename = "busca")]
    pub(crate) kind: Kind,
    #[serde(rename = "consulta")]
    pub(crate) query: String,
    #[serde(rename = "lugar")]
    pub(crate) place: Option<String>,
    #[serde(rename = "de")]
    pub(crate) from: Option<u16>,
    #[serde(rename = "ate")]
    pub(crate) to: Option<u16>,
    #[serde(rename = "inicio")]
    pub(crate) offset: u64,
}

impl Search {
    /// A search with no place and no years, from its first item.
    #[must_use = "a search is only useful when recorded"]
    pub(crate) fn new(kind: Kind, query: String) -> Self {
        Self {
            kind,
            query,
            place: None,
            from: None,
            to: None,
            offset: 0,
        }
    }
}

/// What a search showed.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Seen {
    /// How many items the search found in all; unknown when it was blocked
    /// before answering.
    pub(crate) total: Option<u64>,
    #[serde(rename = "vistos")]
    pub(crate) count: u64,
    /// The identifiers of the items seen, when they are not in `file`.
    #[serde(rename = "itens")]
    pub(crate) items: Vec<String>,
    /// The file that holds the items seen, or the one that was searched.
    #[serde(rename = "arquivo", skip_serializing_if = "Option::is_none")]
    pub(crate) file: Option<PathBuf>,
}

/// One line of the coverage log.
#[derive(Debug, Serialize, Deserialize)]
struct Record {
    #[serde(rename = "quando")]
    when: String,
    #[serde(flatten)]
    search: Search,
    #[serde(flatten)]
    seen: Seen,
    #[serde(rename = "resultado")]
    outcome: Outcome,
    /// Why access is pending.
    #[serde(rename = "motivo", skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

/// The coverage log, open for a search to be recorded.
#[derive(Debug)]
pub(crate) struct Coverage {
    file: File,
    path: PathBuf,
}

impl Coverage {
    /// Opens the log before any request, so that no search is made that
    /// cannot be recorded.
    pub(crate) fn open(path: &Path) -> Result<Self, Error> {
        let file = OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)
            .with_context(|| {
                format!(
                    "não consegui abrir o registro de cobertura {}",
                    path.display()
                )
            })?;
        Ok(Self {
            file,
            path: path.to_owned(),
        })
    }

    /// Records a search that was answered.
    pub(crate) fn record(
        &mut self,
        search: Search,
        seen: Seen,
        outcome: Outcome,
    ) -> Result<(), Error> {
        self.append(search, seen, outcome, None).map(drop)
    }

    /// Records what a failed search leaves behind. A search FamilySearch did
    /// not answer with a result (a 403, a 429, a long pause, an expired login,
    /// a route or an item it did not find, a server or network failure, an
    /// answer in another format) is recorded as pending access, never as a
    /// negative. A search that could not even be asked is recorded only when
    /// part of it was seen before.
    pub(crate) fn record_failure(
        &mut self,
        search: Search,
        seen: Seen,
        error: &Error,
    ) -> Result<(), Error> {
        let recorded = match error {
            Error::Blocked { .. }
            | Error::Restricted { .. }
            | Error::ImageStorage { .. }
            | Error::Paused { .. }
            | Error::SessionExpired
            | Error::SessionRedirected { .. }
            // Inside a search, only an answer of FamilySearch is an input
            // error: a redirect or a 404.
            | Error::Input(_)
            | Error::Other(_) => self.append(
                search,
                seen,
                Outcome::PendingAccess,
                Some(format!("{error:#}")),
            ),
            Error::SessionMissing
            | Error::SessionCap { .. }
            | Error::WriteNotAuthorized
            | Error::SourceNotAttached { .. }
            | Error::BridgeDetached
            | Error::InternalRoutesOff => {
                if seen.count == 0 {
                    return Ok(());
                }
                self.append(search, seen, Outcome::Partial, None)
            }
        };
        recorded.map(drop)
    }

    /// Writes one line of the log and returns it.
    fn append(
        &mut self,
        search: Search,
        seen: Seen,
        outcome: Outcome,
        reason: Option<String>,
    ) -> Result<Record, Error> {
        let record = Record {
            when: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
            search,
            seen,
            outcome,
            reason,
        };
        let line =
            serde_json::to_string(&record).context("não consegui gerar a linha da cobertura")?;
        // One write per line: searches that run at the same time append to
        // the same log, and each line has to land whole.
        self.file
            .write_all(format!("{line}\n").as_bytes())
            .with_context(|| {
                format!(
                    "a busca foi feita, mas não consegui registrá-la em {}: {line}",
                    self.path.display()
                )
            })?;
        Ok(record)
    }
}

/// How many items a list has, as the coverage log counts them.
#[must_use = "the count is only useful when recorded"]
pub(crate) fn count<T>(items: &[T]) -> u64 {
    u64::try_from(items.len()).expect("a length fits in 64 bits")
}

/// One item a search found, as the output and the coverage log show it.
pub(crate) struct Hit {
    /// What identifies the item in the coverage log.
    pub(crate) id: String,
    /// The short line of the item.
    pub(crate) line: String,
    /// The item with `--json`.
    pub(crate) json: Value,
}

/// What a search found.
pub(crate) struct Found {
    /// How many items there are in all, of which `hits` is one page.
    pub(crate) total: u64,
    /// A line about the whole result, printed before the items.
    pub(crate) heading: Option<Hit>,
    pub(crate) hits: Vec<Hit>,
}

/// Makes a search and reports it: records it in the coverage log, prints its
/// items and tells the total. A block is recorded as pending access.
pub(crate) fn report(
    config: &Config,
    log: &Path,
    search: Search,
    find: impl FnOnce() -> Result<Found, Error>,
) -> Result<(), Error> {
    let mut coverage = Coverage::open(log)?;
    let found = match find() {
        Ok(found) => found,
        Err(error) => {
            coverage.record_failure(search, Seen::default(), &error)?;
            return Err(error);
        }
    };
    let (offset, total) = (search.offset, found.total);
    let seen = count(&found.hits);
    let outcome = Outcome::answered(offset, seen, total);
    // What has a heading exists, even with no items under it.
    let outcome = if outcome == Outcome::Negative && found.heading.is_some() {
        Outcome::Read
    } else {
        outcome
    };
    coverage.record(
        search,
        Seen {
            total: Some(total),
            count: seen,
            items: found.hits.iter().map(|hit| hit.id.clone()).collect(),
            file: None,
        },
        outcome,
    )?;
    for hit in found.heading.iter().chain(&found.hits) {
        config.print(&hit.line, &hit.json)?;
    }
    eprintln!(
        "garimpo: {seen} de {total} resultados, a partir do {offset}; busca registrada em {}",
        log.display()
    );
    Ok(())
}

/// Runs a command of the `cobertura` group.
pub(crate) fn run(config: &Config, command: &CoverageCommand) -> Result<(), Error> {
    match command {
        CoverageCommand::Query { terms, coverage } => query(config, terms, &coverage.log),
        CoverageCommand::Record {
            source,
            query,
            outcome,
            place,
            from,
            to,
            seen,
            total,
            reason,
            coverage,
        } => {
            // The name is read as the log reads it back: a place named like
            // a command would pass for a search of garimpo.
            let Ok(kind @ Kind::Elsewhere(_)) = serde_json::from_value(json!(source)) else {
                return Err(Error::Input(format!(
                    "`{source}` é o nome de uma busca do próprio garimpo: diga onde a busca \
                     foi feita, como o nome do arquivo, do site ou do livro"
                )));
            };
            let search = Search {
                place: place.clone(),
                from: *from,
                to: *to,
                ..Search::new(kind, query.clone())
            };
            let seen = Seen {
                total: *total,
                count: *seen,
                ..Seen::default()
            };
            let record =
                Coverage::open(&coverage.log)?.append(search, seen, *outcome, reason.clone())?;
            print(config, &record)
        }
    }
}

/// Prints the searches of the log that hold every term.
fn query(config: &Config, terms: &[String], path: &Path) -> Result<(), Error> {
    let context = || {
        format!(
            "não consegui ler o registro de cobertura {}",
            path.display()
        )
    };
    let log = match fs::read_to_string(path) {
        Ok(log) => log,
        // No log yet: nothing was ever searched.
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        Err(error) => return Err(anyhow::Error::new(error).context(context()).into()),
    };
    let mut found = 0;
    for line in log.lines() {
        let record: Record = serde_json::from_str(line).with_context(context)?;
        let Search {
            kind, query, place, ..
        } = &record.search;
        let file = record.seen.file.as_ref().map(|file| file.display());
        let searched = format!(
            "{kind} {query} {} {}",
            place.as_deref().unwrap_or_default(),
            file.map(|file| file.to_string()).unwrap_or_default()
        );
        if !terms.iter().all(|term| text::holds(&searched, term)) {
            continue;
        }
        found += 1;
        print(config, &record)?;
    }
    if found == 0 {
        eprintln!(
            "garimpo: nenhuma busca registrada com esses termos em {}",
            path.display()
        );
    }
    Ok(())
}

/// Prints one search of the log: outcome, moment, kind, query, place, years,
/// items seen and total.
fn print(config: &Config, record: &Record) -> Result<(), Error> {
    let Search {
        kind,
        query,
        place,
        from,
        to,
        ..
    } = &record.search;
    let year = |year: Option<u16>| year.map(|year| year.to_string()).unwrap_or_default();
    let years = if from.is_some() || to.is_some() {
        Some(format!("{}-{}", year(*from), year(*to)))
    } else {
        None
    };
    let short = [
        record.outcome.to_string(),
        record.when.clone(),
        field(Some(kind)),
        field(Some(query)),
        field(place.as_ref()),
        field(years),
        record.seen.count.to_string(),
        field(record.seen.total),
    ]
    .join("\t");
    config.print(&short, record)
}
