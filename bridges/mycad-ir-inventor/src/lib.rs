//! Independent bridge from cadmpeg's Inventor CadIr into MYcad's
//! parser-neutral Inventor DTO. Neither parser-specific types nor dependencies
//! cross into the MYcad IR crate.

use cadmpeg_ir::codec::Decoded;
use cadmpeg_ir::document::CadIr;
use cadmpeg_ir::products::{ProductDefinitionKind, Storage};
use cadmpeg_ir::transform::Transform as ParserTransform;
use mycad_ir::inventor::{
    InventorDefinitionKind, InventorDefinitionRecord, InventorNormalizedDocument,
    InventorOccurrenceRecord, InventorStorageKind, InventorTopologyIdentity,
    InventorTopologyInventory, InventorBodyTopologyRecord, InventorRegionTopologyRecord,
    InventorShellTopologyRecord, InventorFaceTopologyRecord,
};
use mycad_ir::{SourceFormat, Transform, UnitSystem};

/// Convert the codec's complete decode result, including its source-fidelity
/// sidecar, transfer losses and informational notes.
pub fn convert_decoded(
    decoded: &Decoded,
    format: SourceFormat,
    file_name: impl Into<String>,
    source_path: Option<String>,
    source_version: Option<String>,
) -> Result<InventorNormalizedDocument, String> {
    let fidelity = serde_json::to_string(&decoded.source_fidelity)
        .map_err(|error| format!("serialize Inventor source-fidelity sidecar: {error}"))?;
    let mut diagnostics = decoded.body.notes.clone();
    diagnostics.extend(decoded.body.losses.iter().map(|loss| format!("decode loss: {loss:?}")));
    convert_cadir(
        &decoded.ir,
        format,
        file_name,
        source_path,
        source_version,
        Some(fidelity),
        diagnostics,
    )
}
/// Convert a completed Inventor parser document into the parser-neutral MYcad
/// DTO. source_fidelity_json should be serialized from the codec's fidelity
/// sidecar when the caller has one; no parser type is exposed by this API.
pub fn convert_cadir(
    ir: &CadIr,
    format: SourceFormat,
    file_name: impl Into<String>,
    source_path: Option<String>,
    source_version: Option<String>,
    source_fidelity_json: Option<String>,
    parser_diagnostics: Vec<String>,
) -> Result<InventorNormalizedDocument, String> {
    if !matches!(format, SourceFormat::InventorIpt | SourceFormat::InventorIam) {
        return Err(format!("unsupported MYcad source format for Inventor bridge: {format:?}"));
    }

    let mut definitions = Vec::with_capacity(ir.model.product_definitions.len());
    for definition in &ir.model.product_definitions {
        let kind = match definition.kind {
            Some(ProductDefinitionKind::Part) => InventorDefinitionKind::Part,
            Some(ProductDefinitionKind::Assembly) => InventorDefinitionKind::Assembly,
            Some(ProductDefinitionKind::Group | ProductDefinitionKind::LinkGroup) => InventorDefinitionKind::Group,
            Some(ProductDefinitionKind::Object) => InventorDefinitionKind::Object,
            None => InventorDefinitionKind::Unknown,
        };
        let storage_kind = match &definition.storage {
            Storage::Embedded => InventorStorageKind::Embedded,
            Storage::External(_) => InventorStorageKind::External,
            Storage::File { .. } => InventorStorageKind::File,
        };
        definitions.push(InventorDefinitionRecord {
            source_id: definition.id.as_str().to_owned(),
            kind,
            name: definition.label.clone().or_else(|| definition.source_name.clone()),
            part_number: definition.part_number.clone(),
            description: definition.description.clone(),
            storage_kind,
            storage_payload_json: Some(serde_json::to_string(&definition.storage)
                .map_err(|error| format!("serialize Inventor definition storage: {error}"))?),
            body_source_ids: definition.bodies.iter().map(|id| id.as_str().to_owned()).collect(),
            native_payload_json: Some(serde_json::to_string(definition)
                .map_err(|error| format!("serialize Inventor product definition: {error}"))?),
        });
    }

    let mut occurrences = Vec::with_capacity(ir.model.occurrences.len());
    for occurrence in &ir.model.occurrences {
        let owner_definition_source_id = ir.model.product_definitions.iter()
            .find(|definition| definition.occurrences.contains(&occurrence.id))
            .map(|definition| definition.id.as_str().to_owned());
        occurrences.push(InventorOccurrenceRecord {
            source_id: occurrence.id.as_str().to_owned(),
            definition_source_id: occurrence.prototype.as_str().to_owned(),
            owner_definition_source_id,
            name: occurrence.name.clone(),
            transform: occurrence.transform.map(parser_transform_to_mycad),
            visible: occurrence.visible,
            suppressed: occurrence.suppressed,
            native_payload_json: Some(serde_json::to_string(occurrence)
                .map_err(|error| format!("serialize Inventor occurrence: {error}"))?),
        });
    }

    let topology_inventory = topology_inventory(ir);

    Ok(InventorNormalizedDocument {
        format,
        file_name: file_name.into(),
        source_path,
        source_version,
        parser_version: None,
        // Inventor's admitted ASM/ACIS transfer path and occurrence matrices
        // use millimetres. Do not rescale geometry or placement a second time.
        length_unit: UnitSystem::Millimeter,
        definitions,
        occurrences,
        topology_inventory,
        parser_cadir_snapshot_json: Some(serde_json::to_string(ir)
            .map_err(|error| format!("serialize complete Inventor CadIr snapshot: {error}"))?),
        source_fidelity_json,
        parser_diagnostics,
    })
}

/// Enumerate source identities in the B-Rep and geometry-carrier arenas.
/// This is an inventory, not a conversion into MYcad topology IDs.
fn topology_inventory(ir: &CadIr) -> InventorTopologyInventory {
    let mut inventory = InventorTopologyInventory::default();
    inventory.bodies = ir.geometry.bodies.len();
    inventory.regions = ir.geometry.regions.len();
    inventory.shells = ir.geometry.shells.len();
    inventory.faces = ir.geometry.faces.len();
    inventory.loops = ir.geometry.loops.len();
    inventory.coedges = ir.geometry.coedges.len();
    inventory.edges = ir.geometry.edges.len();
    inventory.vertices = ir.geometry.vertices.len();
    inventory.points = ir.geometry.points.len();
    inventory.surfaces = ir.geometry.surfaces.len();
    inventory.curves = ir.geometry.curves.len();
    inventory.pcurves = ir.geometry.pcurves.len();
    let mut next_id = 1_u64;
    let mut target_by_source = std::collections::BTreeMap::<(String, String), u64>::new();
    macro_rules! collect_ids {
        ($kind:literal, $arena:expr) => {
            for item in &$arena {
                let target_id = next_id;
                next_id += 1;
                let source_id = item.id.as_str().to_owned();
                target_by_source.insert(($kind.to_owned(), source_id.clone()), target_id);
                inventory.identities.push(InventorTopologyIdentity {
                    target_id, kind: $kind.to_owned(), source_id,
                });
            }
        };
    }
    collect_ids!("body", ir.geometry.bodies);
    collect_ids!("region", ir.geometry.regions);
    collect_ids!("shell", ir.geometry.shells);
    collect_ids!("face", ir.geometry.faces);
    collect_ids!("loop", ir.geometry.loops);
    collect_ids!("coedge", ir.geometry.coedges);
    collect_ids!("edge", ir.geometry.edges);
    collect_ids!("vertex", ir.geometry.vertices);
    collect_ids!("point", ir.geometry.points);
    collect_ids!("surface", ir.geometry.surfaces);
    collect_ids!("curve", ir.geometry.curves);
    collect_ids!("pcurve", ir.geometry.pcurves);

    let target = |kind: &str, source_id: &str| {
        target_by_source.get(&(kind.to_owned(), source_id.to_owned())).copied()
    };
    for body in &ir.geometry.bodies {
        let source_id = body.id.as_str().to_owned();
        let target_id = target("body", &source_id).expect("body ID was inventoried");
        let region_ids = ir.geometry.regions.iter().filter(|region| region.body == body.id)
            .filter_map(|region| target("region", region.id.as_str())).collect();
        inventory.body_records.push(InventorBodyTopologyRecord {
            target_id, source_id, kind: format!("{:?}", body.kind),
            name: body.name.clone(), visible: body.visible, region_ids,
            transform_json: body.transform.as_ref().map(serde_json::to_string).transpose()
                .map_err(|error| format!("serialize Inventor body transform: {error}"))?,
            native_payload_json: Some(serde_json::to_string(body)
                .map_err(|error| format!("serialize Inventor body topology: {error}"))?),
        });
    }
    for region in &ir.geometry.regions {
        let source_id = region.id.as_str().to_owned();
        let target_id = target("region", &source_id).expect("region ID was inventoried");
        let body_id = target("body", region.body.as_str())
            .ok_or_else(|| format!("Inventor region {source_id} references missing body {}", region.body.as_str()))?;
        let shell_ids = region.stated_shells().map(|id| {
            target("shell", id.as_str()).ok_or_else(|| format!(
                "Inventor region {source_id} references missing shell {}", id.as_str()
            ))
        }).collect::<Result<Vec<_>, _>>()?;
        inventory.region_records.push(InventorRegionTopologyRecord {
            target_id, source_id, body_id, shell_ids,
            unstated_json: region.unstated.as_ref().map(serde_json::to_string).transpose()
                .map_err(|error| format!("serialize Inventor region completeness: {error}"))?,
            native_payload_json: Some(serde_json::to_string(region)
                .map_err(|error| format!("serialize Inventor region topology: {error}"))?),
        });
    }
    for shell in &ir.geometry.shells {
        let source_id = shell.id.as_str().to_owned();
        let target_id = target("shell", &source_id).expect("shell ID was inventoried");
        let region_id = target("region", shell.region.as_str())
            .ok_or_else(|| format!("Inventor shell {source_id} references missing region {}", shell.region.as_str()))?;
        let face_ids = ir.geometry.faces.iter().filter(|face| face.shell == shell.id)
            .map(|face| target("face", face.id.as_str()).ok_or_else(|| format!(
                "Inventor shell {source_id} has face {} without a topology ID mapping", face.id.as_str()
            )))
            .collect::<Result<Vec<_>, _>>()?;
        inventory.shell_records.push(InventorShellTopologyRecord {
            target_id, source_id, region_id, face_ids,
            members_json: serde_json::to_string(&shell.members)
                .map_err(|error| format!("serialize Inventor shell members: {error}"))?,
            unstated_json: shell.unstated.map(|value| serde_json::to_string(&value))
                .transpose().map_err(|error| format!("serialize Inventor shell completeness: {error}"))?,
            native_payload_json: Some(serde_json::to_string(shell)
                .map_err(|error| format!("serialize Inventor shell topology: {error}"))?),
        });
    }
    for face in &ir.geometry.faces {
        let source_id = face.id.as_str().to_owned();
        let target_id = target("face", &source_id).expect("face ID was inventoried");
        let shell_id = target("shell", face.shell.as_str())
            .ok_or_else(|| format!("Inventor face {source_id} references missing shell {}", face.shell.as_str()))?;
        let loop_ids = face.loops.stated().map(|id| {
            target("loop", id.as_str()).ok_or_else(|| format!(
                "Inventor face {source_id} references missing loop {}", id.as_str()
            ))
        }).collect::<Result<Vec<_>, _>>()?;
        inventory.face_records.push(InventorFaceTopologyRecord {
            target_id, source_id, shell_id, surface_source_id: face.surface.as_str().to_owned(),
            loop_ids, sense: format!("{:?}", face.sense), name: face.name.clone(),
            tolerance_mm: face.tolerance.map(|value| value.get()),
            native_payload_json: Some(serde_json::to_string(face)
                .map_err(|error| format!("serialize Inventor face topology: {error}"))?),
        });
    }
    inventory
}

fn parser_transform_to_mycad(transform: ParserTransform) -> Transform {
    let rows = transform.affine_rows();
    Transform::from_column_major([
        rows[0][0], rows[1][0], rows[2][0], 0.0,
        rows[0][1], rows[1][1], rows[2][1], 0.0,
        rows[0][2], rows[1][2], rows[2][2], 0.0,
        rows[0][3], rows[1][3], rows[2][3], 1.0,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parser_row_transform_becomes_column_major_without_unit_scaling() {
        let parser = ParserTransform::affine([
            [0.0, -1.0, 0.0, 125.0],
            [1.0, 0.0, 0.0, -50.0],
            [0.0, 0.0, 1.0, 12.5],
        ]).unwrap();
        let converted = parser_transform_to_mycad(parser);
        assert_eq!(converted.matrix, [
            0.0, 1.0, 0.0, 0.0,
            -1.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            125.0, -50.0, 12.5, 1.0,
        ]);
    }

    #[test]
    fn empty_cadir_still_produces_a_complete_snapshot_dto() {
        let ir = CadIr::empty();
        let normalized = convert_cadir(
            &ir,
            SourceFormat::InventorIpt,
            "empty.ipt",
            None,
            None,
            None,
            Vec::new(),
        ).unwrap();
        assert_eq!(normalized.length_unit, UnitSystem::Millimeter);
        assert!(normalized.parser_cadir_snapshot_json.is_some());
    }
    #[test]
    fn rejects_non_inventor_source_format() {
        let ir = CadIr::empty();
        assert!(convert_cadir(
            &ir, SourceFormat::Rvm, "not-inventor.rvm", None, None, None, Vec::new(),
        ).is_err());
    }
}
