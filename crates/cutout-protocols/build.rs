use std::{
    collections::BTreeSet,
    env,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Debug, Deserialize)]
struct RegisteredModelSource {
    module: String,
    definition_const: String,
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo manifest dir"));
    emit_replay_decoder_fingerprint(&manifest_dir);
    let source_path = manifest_dir.join("registry/models.json");
    println!("cargo:rerun-if-changed={}", source_path.display());

    let sources = load_sources(&source_path);
    validate_sources(&sources, &source_path);
    let generated = render_sources(&sources);

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("cargo out dir"));
    let output_path = out_dir.join("registry_models.rs");
    fs::write(&output_path, generated).expect("write generated registry models");

    let battery_specs_path = manifest_dir.join("registry/battery-specs.json");
    println!("cargo:rerun-if-changed={}", battery_specs_path.display());
    let battery_specs = fs::read_to_string(&battery_specs_path).unwrap_or_else(|error| {
        panic!("failed to read {}: {error}", battery_specs_path.display());
    });
    let battery_specs: serde_json::Value =
        serde_json::from_str(&battery_specs).unwrap_or_else(|error| {
            panic!(
                "failed to parse {} as JSON: {error}",
                battery_specs_path.display()
            );
        });
    let output_path = out_dir.join("battery_specs.rs");
    fs::write(
        &output_path,
        render_battery_specs(&battery_specs, &battery_specs_path),
    )
    .expect("write generated battery specs");
}

#[allow(clippy::too_many_lines)]
fn render_battery_specs(root: &serde_json::Value, path: &Path) -> String {
    use serde_json::Value;

    fn text<'a>(value: &'a Value, key: &str, path: &Path) -> &'a str {
        value.get(key).and_then(Value::as_str).unwrap_or_else(|| {
            panic!(
                "{} has missing or invalid string field {key}",
                path.display()
            )
        })
    }

    fn optional_text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
        value.get(key).and_then(Value::as_str)
    }

    fn optional_number(value: &Value, key: &str, path: &Path) -> Option<u32> {
        value.get(key).and_then(|field| {
            if field.is_null() {
                None
            } else {
                let value = field.as_u64().unwrap_or_else(|| {
                    panic!("{} has invalid numeric field {key}", path.display())
                });
                Some(u32::try_from(value).unwrap_or_else(|_| {
                    panic!("{} has out-of-range numeric field {key}", path.display())
                }))
            }
        })
    }

    fn optional_millivolts(value: &Value, path: &Path) -> Option<u32> {
        let value = value.get("value_v")?;
        if value.is_null() {
            return None;
        }
        let volts = value
            .as_f64()
            .unwrap_or_else(|| panic!("{} has invalid numeric field value_v", path.display()));
        let rendered = format!("{volts:.3}");
        let (whole, fractional) = rendered.split_once('.').unwrap_or((&rendered, "000"));
        let whole = whole
            .parse::<u32>()
            .unwrap_or_else(|_| panic!("{} has out-of-range voltage value_v", path.display()));
        let fractional = fractional
            .parse::<u32>()
            .unwrap_or_else(|_| panic!("{} has invalid voltage value_v", path.display()));
        Some(whole.saturating_mul(1_000).saturating_add(fractional))
    }

    fn optional_milli_units(value: &Value, key: &str, path: &Path) -> Option<u32> {
        let value = value.get(key)?;
        if value.is_null() {
            return None;
        }
        let amount = value
            .as_f64()
            .unwrap_or_else(|| panic!("{} has invalid numeric field {key}", path.display()));
        let rendered = format!("{amount:.3}");
        let (whole, fractional) = rendered.split_once('.').unwrap_or((&rendered, "000"));
        let whole = whole
            .parse::<u32>()
            .unwrap_or_else(|_| panic!("{} has out-of-range field {key}", path.display()));
        let fractional = fractional
            .parse::<u32>()
            .unwrap_or_else(|_| panic!("{} has invalid field {key}", path.display()));
        Some(whole.saturating_mul(1_000).saturating_add(fractional))
    }

    fn rust_string(value: &str) -> String {
        format!("{value:?}")
    }

    fn rust_integer(value: u32) -> String {
        let digits = value.to_string();
        let first_group_length = digits.len() % 3;
        let mut rendered = String::with_capacity(digits.len() + digits.len() / 3);
        for (index, character) in digits.chars().enumerate() {
            if index != 0
                && index >= first_group_length
                && (index - first_group_length).is_multiple_of(3)
            {
                rendered.push('_');
            }
            rendered.push(character);
        }
        rendered
    }

    fn optional_rust_string(value: Option<&str>) -> String {
        value.map_or_else(
            || "None".to_owned(),
            |value| format!("Some({})", rust_string(value)),
        )
    }

    fn render_text_array(value: &Value) -> String {
        value
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .map(|item| rust_string(item.as_str().unwrap_or_default()))
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn render_sources(value: &Value, path: &Path) -> String {
        value
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .map(|source| {
                format!(
                    "BatterySpecSource {{ url: {}, publisher: {}, source_type: {}, supports: &[{}], note: {} }}",
                    rust_string(text(source, "url", path)),
                    rust_string(text(source, "publisher", path)),
                    rust_string(text(source, "source_type", path)),
                    render_text_array(source.get("supports").unwrap_or(&Value::Null)),
                    optional_rust_string(optional_text(source, "note"))
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    let entries = root
        .get("entries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("{} has no entries array", path.display()));
    let mut entries = entries.clone();
    if let Some(reference_models) = root.get("reference_only_models").and_then(Value::as_array) {
        for reference in reference_models {
            let brand = text(reference, "brand", path);
            let model = text(reference, "model", path);
            let identity = serde_json::json!({
                "manufacturer": brand,
                "model": model,
                "support_tier": text(reference, "support_tier", path),
            });
            let mut normalized = reference.clone();
            normalized["repository_identity"] = identity;
            if let Some(variants) = normalized.get_mut("variants").and_then(Value::as_array_mut) {
                for variant in variants {
                    variant["stock"] = Value::Bool(false);
                }
            }
            entries.push(normalized);
        }
    }
    let mut rows = Vec::new();
    for entry in &entries {
        let identity = entry
            .get("repository_identity")
            .unwrap_or_else(|| panic!("{} entry has no repository_identity", path.display()));
        let manufacturer = rust_string(text(identity, "manufacturer", path));
        let model = rust_string(text(identity, "model", path));
        let support_tier = rust_string(text(identity, "support_tier", path));
        let inmotion_v2_model_id = identity
            .get("inmotion_v2_model_id")
            .and_then(Value::as_u64)
            .map(|model_id| {
                u8::try_from(model_id).unwrap_or_else(|_| {
                    panic!("{} has out-of-range InMotion V2 model ID", path.display())
                })
            })
            .map_or_else(|| "None".to_owned(), |model_id| format!("Some({model_id})"));
        let veteran_model_ids = identity
            .get("veteran_model_ids")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .map(|model_id| {
                model_id.as_u64().map_or_else(
                    || panic!("{} has invalid Veteran model ID", path.display()),
                    |model_id| format!("{model_id}u16"),
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let variants = entry
            .get("variants")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("{} entry has no variants array", path.display()));
        for variant in variants {
            let topology = variant.get("topology").unwrap_or(&Value::Null);
            let series = optional_number(topology, "series_cells", path)
                .map_or_else(|| "None".to_owned(), |n| format!("Some({n}u16)"));
            let parallel = optional_number(topology, "parallel_cells", path)
                .map_or_else(|| "None".to_owned(), |n| format!("Some({n}u16)"));
            let battery_groups = optional_number(topology, "battery_groups", path)
                .map_or_else(|| "None".to_owned(), |n| format!("Some({n}u16)"));
            let voltages = variant
                .get("voltages")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            let rendered_voltages = voltages
                .iter()
                .map(|voltage| {
                    let value = optional_millivolts(voltage, path)
                        .map_or_else(|| "None".to_owned(), |n| format!("Some({})", rust_integer(n)));
                    let basis = match text(voltage, "basis", path) {
                        "marketed" => "VoltageBasis::Marketed",
                        "full_charge" => "VoltageBasis::FullCharge",
                        "nominal" => "VoltageBasis::Nominal",
                        "unknown" => "VoltageBasis::Unknown",
                        other => panic!("{} has unsupported voltage basis {other}", path.display()),
                    };
                    format!(
                        "PackVoltage {{ value_millivolts: {value}, basis: {basis}, source_note: {} }}",
                        optional_rust_string(optional_text(voltage, "source_note"))
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            let rendered_sources =
                render_sources(variant.get("sources").unwrap_or(&Value::Null), path);
            let caveats = variant
                .get("caveats")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            let caveats = caveats
                .iter()
                .map(|caveat| rust_string(caveat.as_str().unwrap_or_default()))
                .collect::<Vec<_>>()
                .join(", ");
            let advertised_milliwatt_hours = optional_milli_units(variant, "advertised_wh", path);
            let advertised_wh = advertised_milliwatt_hours
                .filter(|energy| energy.is_multiple_of(1_000))
                .map(|energy| energy / 1_000);
            let amp_hours = optional_milli_units(variant, "amp_hours", path);
            rows.push(format!(
                "StockPackVariant {{ manufacturer: {manufacturer}, model: {model}, support_tier: {support_tier}, veteran_model_ids: &[{veteran_model_ids}], inmotion_v2_model_id: {inmotion_v2_model_id}, name: {}, stock: {}, advertised_wh: {}, advertised_milliwatt_hours: {}, amp_hours_milliamp_hours: {}, series_cells: {series}, parallel_strings: {parallel}, battery_groups: {battery_groups}, cell_chemistry: {}, topology_evidence: {}, repository_topology_evidence: {}, voltages: &[{rendered_voltages}], sources: &[{rendered_sources}], caveats: &[{caveats}] }}",
                optional_rust_string(optional_text(variant, "name")),
                variant.get("stock").and_then(Value::as_bool).unwrap_or(false),
                advertised_wh.map_or_else(|| "None".to_owned(), |n| format!("Some({n}u32)")),
                advertised_milliwatt_hours
                    .map_or_else(|| "None".to_owned(), |n| format!("Some({}u32)", rust_integer(n))),
                amp_hours.map_or_else(|| "None".to_owned(), |n| format!("Some({}u32)", rust_integer(n))),
                optional_rust_string(optional_text(topology, "cell_chemistry")),
                optional_rust_string(optional_text(topology, "evidence")),
                optional_rust_string(optional_text(variant, "repository_topology_evidence")),
            ));
        }
    }

    let cell_references = root
        .get("cell_references")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .map(|cell| {
            let voltage = optional_number(cell, "nominal_voltage_millivolts", path)
                .map_or_else(|| "None".to_owned(), |value| format!("Some({value})"));
            format!(
                "BatteryCellReference {{ manufacturer: {}, cell_model: {}, nominal_voltage_millivolts: {voltage}, sources: &[{}], caveats: &[{}] }}",
                rust_string(text(cell, "manufacturer", path)),
                rust_string(text(cell, "cell_model", path)),
                render_sources(cell.get("sources").unwrap_or(&Value::Null), path),
                render_text_array(cell.get("caveats").unwrap_or(&Value::Null)),
            )
        })
        .collect::<Vec<_>>()
        .join(",\n");

    format!(
        "// @generated from registry/battery-specs.json by build.rs; do not edit.\n\
         /// Complete evidence-backed stock-pack catalog compiled from the crate-local JSON source.\n\
         pub static STOCK_PACK_VARIANTS: &[StockPackVariant] = &[{}];\n\
         /// Cell-level references that do not imply a complete battery pack.\n\
         pub static BATTERY_CELL_REFERENCES: &[BatteryCellReference] = &[{}];\n",
        rows.join(",\n"),
        cell_references,
    )
}

/// Fingerprints the interpreter source, rather than a Git ref or the original capture library.
///
/// Scope: workspace Cargo.toml and Cargo.lock; core/protocol Cargo.toml files; this build.rs;
/// all Rust files recursively under both crates' src directories; and all files recursively
/// under the protocol registry directory. Generated output, host paths, environment values,
/// timestamps, enabled features, and compiler identity are not part of this source fingerprint.
///
/// Packaged crates without this complete workspace scope leave the fingerprint unavailable;
/// they never substitute a partial digest. The candidate workspace must contain this exact
/// protocol crate, so unrelated parent directories cannot supply sibling source inputs.
///
/// SHA256 input starts with the versioned domain below, followed by inputs sorted by their
/// slash-separated workspace-relative names. Each input is framed as an eight-byte big-endian
/// name length, name bytes, an eight-byte big-endian content length, and exact file bytes.
fn emit_replay_decoder_fingerprint(manifest_dir: &Path) {
    let Some(workspace) = manifest_dir.parent().and_then(Path::parent) else {
        return;
    };
    let Ok(actual_crate) = fs::canonicalize(manifest_dir) else {
        return;
    };
    if fs::canonicalize(workspace.join("crates/cutout-protocols")).ok() != Some(actual_crate) {
        return;
    }
    let mut inputs = BTreeSet::from([
        "Cargo.toml".to_owned(),
        "Cargo.lock".to_owned(),
        "crates/cutout-core/Cargo.toml".to_owned(),
        "crates/cutout-protocols/Cargo.toml".to_owned(),
        "crates/cutout-protocols/build.rs".to_owned(),
        "crates/cutout-core/src/lib.rs".to_owned(),
        "crates/cutout-protocols/src/lib.rs".to_owned(),
        "crates/cutout-protocols/registry/models.json".to_owned(),
    ]);
    let directories = [
        ("crates/cutout-core/src", true),
        ("crates/cutout-protocols/src", true),
        ("crates/cutout-protocols/registry", false),
    ];
    if inputs
        .iter()
        .any(|relative| !workspace.join(relative).is_file())
        || directories
            .iter()
            .any(|(directory, _)| !workspace.join(directory).is_dir())
    {
        return;
    }
    for (directory, rust_only) in directories {
        collect_replay_decoder_inputs(workspace, directory, rust_only, &mut inputs);
    }

    let mut digest = Sha256::new();
    digest.update(b"cutout-replay-decoder-source-v1\0");
    for relative in inputs {
        // Cargo resolves these paths relative to this crate, independently of the host checkout.
        println!("cargo:rerun-if-changed=../../{relative}");
        let bytes = fs::read(workspace.join(&relative))
            .unwrap_or_else(|error| panic!("read decoder fingerprint input {relative}: {error}"));
        digest.update(
            u64::try_from(relative.len())
                .expect("fingerprint input name length fits u64")
                .to_be_bytes(),
        );
        digest.update(relative.as_bytes());
        digest.update(
            u64::try_from(bytes.len())
                .expect("fingerprint input content length fits u64")
                .to_be_bytes(),
        );
        digest.update(&bytes);
    }
    println!(
        "cargo:rustc-env=CUTOUT_REPLAY_DECODER_SOURCE_SHA256={}",
        hex::encode(digest.finalize())
    );
}

fn collect_replay_decoder_inputs(
    workspace: &Path,
    directory: &str,
    rust_only: bool,
    inputs: &mut BTreeSet<String>,
) {
    // Watching each directory detects additions/removals, including new nested source trees.
    println!("cargo:rerun-if-changed=../../{directory}");
    let entries = fs::read_dir(workspace.join(directory))
        .unwrap_or_else(|error| panic!("read decoder fingerprint directory {directory}: {error}"));
    for entry in entries {
        let entry = entry.expect("read decoder fingerprint directory entry");
        let name = entry.file_name();
        let name = name
            .to_str()
            .expect("decoder fingerprint input names must be UTF-8");
        let relative = format!("{directory}/{name}");
        if entry
            .file_type()
            .expect("read decoder fingerprint input type")
            .is_dir()
        {
            collect_replay_decoder_inputs(workspace, &relative, rust_only, inputs);
        } else if !rust_only
            || entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "rs")
        {
            inputs.insert(relative);
        }
    }
}

fn load_sources(path: &Path) -> Vec<RegisteredModelSource> {
    let contents = fs::read_to_string(path).unwrap_or_else(|error| {
        panic!("failed to read {}: {error}", path.display());
    });
    serde_json::from_str(&contents).unwrap_or_else(|error| {
        panic!("failed to parse {} as JSON: {error}", path.display());
    })
}

fn validate_sources(sources: &[RegisteredModelSource], path: &Path) {
    assert!(
        !sources.is_empty(),
        "{} must define at least one registered model",
        path.display()
    );

    let mut seen = BTreeSet::new();
    for source in sources {
        assert!(
            !source.module.trim().is_empty(),
            "{} contains an empty module name",
            path.display()
        );
        assert!(
            !source.definition_const.trim().is_empty(),
            "{} contains an empty definition const name",
            path.display()
        );
        let key = (&source.module, &source.definition_const);
        assert!(
            seen.insert(key),
            "{} contains duplicate module/definition entries for {}::{}",
            path.display(),
            source.module,
            source.definition_const
        );
    }
}

fn render_sources(sources: &[RegisteredModelSource]) -> String {
    let mut output = String::from("// @generated by build.rs; do not edit by hand.\n\n");

    write!(
        output,
        "/// Structured source data for statically registered models.\n\
         pub const REGISTERED_MODEL_DEFINITIONS: [RegisteredModelDefinition; {}] = [\n",
        sources.len()
    )
    .expect("write generated registry definitions");
    for source in sources {
        writeln!(
            output,
            "    {}::{},\n",
            source.module, source.definition_const
        )
        .expect("write generated registry definition source");
    }
    output.push_str("];\n\n");

    write!(
        output,
        "/// Registry entries exposed to identification and validation.\n\
         pub const MODEL_REGISTRY: [&ModelRegistryEntry; {}] = [\n",
        sources.len()
    )
    .expect("write generated model registry");
    for (index, _) in sources.iter().enumerate() {
        writeln!(
            output,
            "    REGISTERED_MODEL_DEFINITIONS[{index}].registry,"
        )
        .expect("write generated model registry entry");
    }
    output.push_str("];\n\n");

    write!(
        output,
        "/// Catalog entries exposed to model resolution and host surfaces.\n\
         pub const MODEL_CATALOG: [ModelCatalogEntry; {}] = [\n",
        sources.len()
    )
    .expect("write generated model catalog");
    for (index, _) in sources.iter().enumerate() {
        writeln!(
            output,
            "    REGISTERED_MODEL_DEFINITIONS[{index}].catalog_entry(),"
        )
        .expect("write generated model catalog entry");
    }
    output.push_str("];\n\n");

    write!(
        output,
        "/// Session constructors keyed by the generated model catalog.\n\
         pub const SESSION_REGISTRATIONS: [SessionRegistration; {}] = [\n",
        sources.len()
    )
    .expect("write generated session registrations");
    for (index, _) in sources.iter().enumerate() {
        writeln!(
            output,
            "    REGISTERED_MODEL_DEFINITIONS[{index}].session_registration(),"
        )
        .expect("write generated session registration entry");
    }
    output.push_str("];\n");

    output
}
