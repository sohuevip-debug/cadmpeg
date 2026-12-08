# MYcad Inventor bridge

This crate is the independent integration layer between `cadmpeg-codec-inventor`
and the parser-neutral Inventor DTO in `sohuevip-debug/cad-IR`.

## API

`convert_decoded` is the preferred entry point: it accepts the complete codec `Decoded` result and carries its `SourceFidelity`, decode losses and notes. `convert_cadir` is also available when a caller already has the document and supplies fidelity/diagnostics separately. Both accept the parser's completed `cadmpeg_ir::document::CadIr`
and returns `mycad_ir::inventor::InventorNormalizedDocument`. It accepts the
MYcad source format (`InventorIpt` or `InventorIam`), source metadata, an
optional serialized source-fidelity sidecar, and parser diagnostics.

## Mapped in this first pass

- Product definitions: source identity, kind, label/name, part number,
  description, storage kind, storage payload, and owned body source IDs.
- Occurrences: source identity, prototype definition, owning definition
  metadata, name, placement, visibility, and suppression.
- Transform convention: parser affine rows are transposed into MYcad's
  column-major 4x4 convention. Millimetre translations are not rescaled.
- The full geometry, model and design arenas, complete serialized CadIr
  document (including native namespaces), and optional fidelity sidecar are
  retained as native JSON payloads so unsupported data is not discarded.

## Deliberate limitations

- The parser currently does not expose a uniquely grounded placed-parent path
  for every nested occurrence. Occurrences are therefore emitted as roots;
  owner-definition membership is retained as metadata, not guessed as a
  specific parent occurrence.
- B-Rep topology, curves, surfaces, p-curves, appearances/material bindings,
  typed OLE properties, design history, drawings and PMI are not yet mapped
  into dedicated MYcad records. Their source arenas are retained verbatim as
  JSON native snapshots in this stage.
- External and linked documents are not opened by the bridge.
- The parser's declared support level is not the MYcad adapter's capability
  level. This bridge currently does not advertise mesh or B-Rep import.

## Validation

Unit tests cover row/column transform conversion and format rejection.
Tests have been added but not run. No build or test command was run as part
of this integration work.
