//! Independent bridge from cadmpeg's Inventor CadIr into MYcad's
//! parser-neutral Inventor DTO. Neither parser-specific types nor dependencies
//! cross into the MYcad IR crate.

use cadmpeg_ir::codec::Decoded;
use cadmpeg_ir::document::CadIr;
use cadmpeg_ir::products::{ProductDefinitionKind, Storage};
use cadmpeg_ir::transform::Transform as ParserTransform;
use mycad_ir::inventor::{
    InventorDefinitionKind, InventorDefinitionRecord, InventorNormalizedDocument,
    InventorOccurrenceRecord, InventorStorageKind,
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
        geometry_snapshot_json: Some(serde_json::to_string(&ir.geometry)
            .map_err(|error| format!("serialize Inventor geometry arenas: {error}"))?),
        model_snapshot_json: Some(serde_json::to_string(&ir.model)
            .map_err(|error| format!("serialize Inventor model arenas: {error}"))?),
        design_snapshot_json: Some(serde_json::to_string(&ir.design)
            .map_err(|error| format!("serialize Inventor design arenas: {error}"))?),
        parser_cadir_snapshot_json: Some(serde_json::to_string(ir)
            .map_err(|error| format!("serialize complete Inventor CadIr snapshot: {error}"))?),
        source_fidelity_json,
        parser_diagnostics,
    })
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
        assert!(normalized.geometry_snapshot_json.is_some());
        assert!(normalized.model_snapshot_json.is_some());
        assert!(normalized.design_snapshot_json.is_some());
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
