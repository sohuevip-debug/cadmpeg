# MYcad Inventor bridge

This crate is the independent integration layer between `cadmpeg-codec-inventor`
and the parser-neutral Inventor DTO in `sohuevip-debug/cad-IR`.

## API

`convert_decoded` is the preferred entry point: it accepts the complete codec
`Decoded` result and carries its `SourceFidelity`, decode losses and notes.
`convert_cadir` is also available when a caller already has the document and
supplies fidelity/diagnostics separately. Both return
`mycad_ir::inventor::InventorNormalizedDocument`; callers provide the MYcad
source format (`InventorIpt` or `InventorIam`) and source file metadata.

## Mapped in this first pass

- Product definitions: source identity, kind, label/name, part number,
  description, storage kind, storage payload, and owned body source IDs.
- Occurrences: source identity, prototype definition, owning definition
  metadata, name, placement, visibility, and suppression.
- Transform convention: parser affine rows are transposed into MYcad's
  column-major 4x4 convention. Millimetre translations are not rescaled.
- The complete serialized CadIr document (geometry, model, design and native
  namespaces together) and optional fidelity sidecar are retained once as
  native JSON payloads; arenas are not redundantly serialized into separate
  duplicate snapshots.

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


## B-Rep topology inventory

`convert_cadir` now enumerates the parser's source IDs and counts for bodies, regions, shells, faces, loops, coedges, edges, vertices, points, surfaces, curves, and pcurves. The parser-native identities are transferred to `InventorTopologyInventory`; no MYcad topology IDs are fabricated. This is an inventory/provenance milestone only. Native `BRepTopology` conversion, geometry-carrier conversion, and source-to-target relationship validation remain pending.


## Inventor topology ID and incidence stage

The bridge now builds one deterministic document-local ID map across all source arenas (body, region, shell, face, loop, coedge, edge, vertex, point, surface, curve, pcurve). Each mapping entry retains the arena kind and parser source ID alongside its target numeric ID.

Typed records currently map Body → Region → Shell → Face ownership and references, including ordered shell references and partial-state metadata, face surface source IDs, and loop references. The bridge rejects missing body/region/shell/face/loop mappings rather than silently dropping topology links. This is a typed intermediate DTO; it is not yet a populated MYcad BRepTopology. Next: Loop → Coedge → Edge → Vertex incidence, followed by geometry carriers and p-curves.
