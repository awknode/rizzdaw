use rizz_core::{DeviceId, TrackId};
use rizz_dsp::forge::params::V1;
use rizz_vm::forge::control::ScalarControl;
use rizz_vm::forge::matrix::{
    MATRIX_SECTION_MAX_ROWS, matrix_section_required_height, matrix_section_view,
};
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    }
}
fn draft_with_routes(slots: &[u64]) -> Result<Draft, String> {
    let routes: Vec<Value> = slots
        .iter()
        .map(|slot| json!({"slot":slot,"source":"lfo1","dest":"filter1.cutoff","depth":0.0}))
        .collect();
    Draft::new(
        target(),
        json!({"version":1,"preset":"FW28","set":{},"route":routes}),
    )
}
fn empty_slot_row(slot: u64) -> Result<Value, String> {
    let empty = draft_with_routes(&[])?;
    let key = format!("matrix.{slot}.depth");
    let descriptor = V1::get(&key);
    let control = ScalarControl::bind(&empty, &key);
    let mut set_plain_probe = draft_with_routes(&[])?;
    let set_plain_result = set_plain_probe.set_plain(&key, 0.25).err();
    Ok(json!({
        "slot":slot,
        "key":key,
        "descriptorExists":descriptor.is_some(),
        "descriptorRange":descriptor.map(|d| json!({"min":d.min,"max":d.max,"default":d.default,"unit":d.unit})),
        "controlBindableWhenRouteEmpty":control.is_some(),
        "setPlainWhenRouteEmptyError":set_plain_result,
    }))
}
fn depth_row(row: &rizz_vm::forge::matrix::MatrixRouteRowView) -> Value {
    json!({
        "slot":row.slot,
        "sourceFocusOrder":row.source.focus_order,
        "viaFocusOrder":row.via.focus_order,
        "destinationFocusOrder":row.destination.focus_order,
        "depthFocusOrder":row.depth.focus_order,
        "removeFocusOrder":row.remove.focus_order,
        "depth":{
            "physicalValue":row.depth.physical_value,
            "normalized":row.depth.normalized,
            "keyboardStep":row.depth.keyboard_step,
            "keyboardFineStep":row.depth.keyboard_fine_step,
            "valueText":row.depth.value_text,
            "unit":row.depth.unit,
            "baseDepth":row.depth.base_depth,
            "depthOverridden":row.depth.depth_overridden,
        },
        "choiceCounts":{"source":row.source.choices.len(),"via":row.via.choices.len(),"destination":row.destination.choices.len()},
        "choiceKeyboardSteps":{"source":row.source.keyboard_step,"via":row.via.keyboard_step,"destination":row.destination.keyboard_step},
    })
}
fn section_for(slots: &[u64], width: f32) -> Result<Value, String> {
    let draft = draft_with_routes(slots)?;
    let compact = width < 620.;
    let height =
        matrix_section_required_height(compact, slots.len(), slots.len() < MATRIX_SECTION_MAX_ROWS);
    let view = matrix_section_view(&draft, width, height)?;
    Ok(json!({
        "inputSlots":slots,
        "width":width,
        "height":height,
        "rowCount":view.row_count,
        "full":view.full,
        "statusText":view.status_text,
        "addRoute":view.add_route.as_ref().map(|add| json!({"slot":add.slot,"focusOrder":add.focus_order,"label":add.label})),
        "rows":view.rows.iter().map(depth_row).collect::<Vec<_>>(),
    }))
}
fn main() -> Result<(), String> {
    let empty_slots = (1..=16u64)
        .map(empty_slot_row)
        .collect::<Result<Vec<_>, _>>()?;
    let empty = section_for(&[], 800.)?;
    let sparse = section_for(&[1, 16], 800.)?;
    let full = section_for(&(1..=16u64).collect::<Vec<_>>(), 800.)?;
    let compact_sparse = section_for(&[1, 16], 300.)?;
    let output = json!({
        "fixture":"fw28-keyboard-paging-descriptor-bounds",
        "schema":1,
        "source":"direct canonical matrix_section_view, V1 descriptor and ScalarControl execution compared with the actual Studio matrix editor structure in crates/rizz-ui/src/views/forge/modulation.rs; Studio keyboard behavior is structurally extracted, not rendered",
        "emptyRouteDescriptorMatrix":empty_slots,
        "canonicalSections":{"empty":empty,"sparseSlots1And16":sparse,"full1Through16":full,"compactSparseSlots1And16":compact_sparse},
        "keyboardPagingFindings":{
            "canonicalEmpty":"zero route rows are emitted, so there are no dead focus stops for empty slots1–16; only Add route has focus order1",
            "canonicalSparse":"occupied route rows are compacted into contiguous row-major focus order; slot16 follows slot1 immediately as focus orders6–10 rather than occupying order76–80",
            "canonicalFull":"16 rows produce focus orders1–80, row-major source/via/destination/depth/remove; Add route absent when full",
            "actualStudio":"matrix() iterates d.routes().to_vec() only; empty slots are not instantiated as rows. It relies on egui focus order for emitted controls rather than exposing explicit focus indices, and likewise skips empty slots",
            "emptySlotControl":"matrix.N.depth descriptors exist for slots1–16, but ScalarControl is not bindable and Draft::set_plain fails while the route is absent",
            "pagingBoundary":"neither canonical matrix_section_view nor actual Studio matrix() implements PageUp/PageDown route paging; keyboard paging here means focus traversal across row controls"
        },
        "physicalDescriptorSupport":{
            "matrixDepthRange":"physical -1..1, normalized canonical scalar domain, coarse keyboard step0.01 and fine0.001 for occupied rows at depth0",
            "choiceRanges":{"source":"22 canonical sources","via":"None plus 22 canonical sources =23 options","destination":"canonical destination registry count reported per row"},
            "emptyRouteWrites":"direct physical writes to depth for absent routes are rejected; a route must exist before depth override editing"
        },
        "driftByKey":{
            "matrix.1.depth":"descriptor exists when empty but control/write unavailable until route exists; occupied focus order matches actual occupied-row structure",
            "matrix.16.depth":"same empty-route unavailability; sparse canonical focus order compacts to6–10 instead of preserving numeric slot position",
            "matrix.focusOrder":"canonical exposes explicit stable focus_order values; actual Studio leaves exact focus order to egui traversal and does not publish equivalent indices",
            "matrix.paging":"no PageUp/PageDown empty-slot paging exists in either implementation"
        },
        "boundaries":[
            "structural Studio comparison only; no egui frame/tab traversal was rendered",
            "focus_order is canonical view metadata, not a claim that Studio exposes the same accessibility ordering API",
            "keyboard step values are canonical control metadata; actual Studio Knob consumes them through f32 conversion as documented in FW26/FW27",
            "no Studio behavior changed and no product UI joined"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
