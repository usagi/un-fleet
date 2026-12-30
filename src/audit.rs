use crate::{
	config::{Fleet, Project, Rule, digest, value},
	store::Store,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum State {
	Exact,
	Custom,
	Different,
	Missing,
	Invalid,
}

#[derive(Serialize)]
pub struct Observation {
	pub state: State,
	pub sha256: Option<String>,
	pub exception: Option<String>,
}
fn observe(rule: &Rule, actual: Option<Vec<u8>>, exception: Option<String>) -> Observation {
	let state = match &actual {
		None => State::Missing,
		Some(b) if *b == rule.source => State::Exact,
		Some(b) => match &rule.key {
			Some(k) => match value(b, k) {
				Ok(current) if value(&rule.source, k).is_ok_and(|expected| expected == current) => State::Custom,
				Ok(_) => State::Different,
				Err(_) => State::Invalid,
			},
			None => State::Different,
		},
	};
	Observation {
		state,
		sha256: actual.map(|b| digest(&b)),
		exception,
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Alignment {
	Exact,
	Custom,
	Exception,
	Drift,
	Invalid,
	Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
	Absent,
	Incomplete,
	Verified,
	Delivered,
	Unknown,
}

#[derive(Serialize)]
pub struct Record {
	pub project: String,
	pub host: Option<String>,
	pub files: BTreeMap<String, Observation>,
	pub delivery: Delivery,
	pub receive: bool,
	pub alignment: Alignment,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub error: Option<String>,
}

impl Record {
	pub async fn inspect(f: &Fleet, p: &Project, manifest: &[u8], apply: bool) -> Self {
		let mut report = Self {
			project: p.name.clone(),
			host: p.host.clone(),
			files: BTreeMap::new(),
			delivery: Delivery::Unknown,
			receive: p.receive,
			alignment: Alignment::Unknown,
			error: None,
		};
		if let Err(e) = report.scan(f, p, manifest, apply).await {
			report.error = Some(format!("{e:#}"));
		}
		report
	}
	async fn scan(&mut self, f: &Fleet, p: &Project, manifest: &[u8], apply: bool) -> Result<()> {
		let store = Store::open(f, p).await?;
		let mut alignment = Alignment::Exact;
		for rule in &f.files {
			let data = store.read(&rule.name).await.with_context(|| format!("inspect {}", rule.name))?;
			let observed = observe(rule, data, p.exceptions.get(&rule.name).cloned());
			alignment = alignment.max(match observed.state {
				State::Exact => Alignment::Exact,
				State::Custom => Alignment::Custom,
				State::Invalid => Alignment::Invalid,
				State::Missing | State::Different if observed.exception.is_some() => Alignment::Exception,
				State::Missing | State::Different => Alignment::Drift,
			});
			self.files.insert(rule.name.clone(), observed);
		}
		self.alignment = alignment;
		let write = apply && p.receive;
		self.delivery = delivery(&store, f, manifest, write).await?;
		Ok(())
	}
}

// The manifest is the completion marker. Never repair or replace a different delivery in place.
async fn delivery(store: &Store, f: &Fleet, manifest: &[u8], write: bool) -> Result<Delivery> {
	let dir = format!(".local/fleet/{}", digest(manifest));
	let files = format!("{dir}/files");
	for part in [".local", ".local/fleet", dir.as_str()] {
		if !store.directory(part, write).await? {
			return Ok(Delivery::Absent);
		}
	}
	let marker = format!("{dir}/manifest.json");
	let published = store.read(&marker).await?;
	if let Some(bytes) = &published {
		ensure!(bytes == manifest, "manifest conflict; inspect the existing copy");
	}
	let present = store.directory(&files, false).await?;
	ensure!(present || published.is_none(), "published delivery lacks files directory");
	if !present && write {
		store.directory(&files, true).await?;
	}
	let mut missing = Vec::new();
	for r in &f.files {
		let path = format!("{files}/{}", r.name);
		match store.read(&path).await? {
			Some(bytes) => ensure!(bytes == r.source, "delivery conflict for {}; inspect the existing copy", r.name),
			None => missing.push((path, r)),
		}
	}
	if published.is_some() {
		ensure!(missing.is_empty(), "published delivery lacks files");
		return Ok(Delivery::Verified);
	}
	if !write {
		return Ok(Delivery::Incomplete);
	}
	for (path, rule) in missing {
		store.write_new(&path, &rule.source).await?;
	}
	store.write_new(&marker, manifest).await?;
	Ok(Delivery::Delivered)
}
