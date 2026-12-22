use rizz_core::{DeviceId, TrackId};
use rizz_vm::forge::matrix::{
    MATRIX_SECTION_MAX_ROWS, matrix_section_required_height, matrix_section_view,
};
use rizz_vm::forge::modulation::{SOURCES, destinations};
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    }
}

fn dense_draft() -> Result<Draft, String> {
    let dests = destinations();
    let routes: Vec<_> = (1..=16u64)
        .map(|slot| {
            let source = SOURCES[(slot as usize - 1) % SOURCES.len()];
            let via = (slot % 2 == 0).then_some(SOURCES[(slot as usize + 7) % SOURCES.len()]);
            let dest = dests[(slot as usize - 1) % dests.len()].key;
            let mut route = json!({
                "slot":slot,
                "source":source,
                "dest":dest,
                "depth":0.0
            });
            if let Some(via) = via {
                route["via"] = json!(via);
            }
            route
        })
        .collect();
    Draft::new(
        target(),
        json!({"version":1,"preset":"Dense Matrix","set":{},"route":routes}),
    )
}

fn text_probe(text: &str, lane_width: f32) -> Value {
    let chars = text.chars().count();
    let reference_widths = [6.0f32, 7.0, 8.0, 9.0]
        .into_iter()
        .map(|probe| {
            let estimated = chars as f32 * probe;
            json!({
                "logicalPointsPerChar":probe,
                "estimatedWidth":estimated,
                "fitsLaneBounds":estimated<=lane_width,
                "overflowPastLaneBounds":(estimated-lane_width).max(0.0),
            })
        })
        .collect::<Vec<_>>();
    json!({
        "text":text,
        "chars":chars,
        "utf8Bytes":text.len(),
        "laneWidth":lane_width,
        "referenceWidths":reference_widths,
    })
}

fn lane_measure(caption: &str, value: &str, width: f32) -> Value {
    json!({
        "valueProbe":text_probe(value,width),
        "captionSpaceValueProbe":text_probe(&format!("{caption} {value}"),width),
    })
}

fn longest_option<'a>(labels: impl Iterator<Item = &'a str>) -> (&'a str, usize) {
    labels
        .map(|label| (label, label.chars().count()))
        .max_by_key(|(_, chars)| *chars)
        .expect("nonempty choice list")
}

fn longest_options<'a>(labels: impl Iterator<Item = &'a str>) -> (Vec<&'a str>, usize) {
    let labels: Vec<&str> = labels.collect();
    let longest = labels
        .iter()
        .map(|label| label.chars().count())
        .max()
        .expect("nonempty choice list");
    (
        labels
            .into_iter()
            .filter(|label| label.chars().count() == longest)
            .collect(),
        longest,
    )
}

fn main() -> Result<(), String> {
    let draft = dense_draft()?;
    assert_eq!(draft.routes().len(), MATRIX_SECTION_MAX_ROWS);
    let widths = [280.0f32, 360.0, 619.0, 620.0, 768.0, 960.0];
    let source_longest = longest_option(SOURCES.iter().copied());
    let via_longest = longest_option(std::iter::once("None").chain(SOURCES.iter().copied()));
    let destination_longest =
        longest_option(destinations().iter().map(|descriptor| descriptor.key));
    let source_longest_all = longest_options(SOURCES.iter().copied());
    let via_longest_all = longest_options(std::iter::once("None").chain(SOURCES.iter().copied()));
    let destination_longest_all =
        longest_options(destinations().iter().map(|descriptor| descriptor.key));

    let width_rows = widths
        .into_iter()
        .map(|width| {
            let compact = width < 620.0;
            let height = matrix_section_required_height(compact, MATRIX_SECTION_MAX_ROWS, false);
            let view = matrix_section_view(&draft, width, height).expect("matrix view");
            let first = &view.rows[0];
            let longest_rows = json!({
                "source":{
                    "label":source_longest.0,
                    "chars":source_longest.1,
                    "probe":text_probe(source_longest.0,first.source.bounds.width),
                },
                "via":{
                    "label":via_longest.0,
                    "chars":via_longest.1,
                    "probe":text_probe(via_longest.0,first.via.bounds.width),
                },
                "destination":{
                    "label":destination_longest.0,
                    "chars":destination_longest.1,
                    "probe":text_probe(destination_longest.0,first.destination.bounds.width),
                },
                "removeButton":{
                    "label":first.remove.label,
                    "chars":first.remove.label.chars().count(),
                    "probe":text_probe(&first.remove.label,first.remove.bounds.width),
                }
            });
            let rows = view
                .rows
                .iter()
                .map(|row| {
                    json!({
                        "slot":row.slot,
                        "sourceValue":row.source_value,
                        "viaValue":row.via_value,
                        "destinationValue":row.destination_value,
                        "focusOrders":{
                            "source":row.source.focus_order,
                            "via":row.via.focus_order,
                            "destination":row.destination.focus_order,
                            "depth":row.depth.focus_order,
                            "remove":row.remove.focus_order,
                        },
                        "laneBounds":{
                            "source":row.source.bounds,
                            "via":row.via.bounds,
                            "destination":row.destination.bounds,
                            "depth":row.depth.bounds,
                            "remove":row.remove.bounds,
                        },
                        "selectedLabels":{
                            "source":lane_measure("Source",&row.source_value,row.source.bounds.width),
                            "via":lane_measure("Via",row.via_value.as_deref().unwrap_or("none"),row.via.bounds.width),
                            "destination":lane_measure("Destination",&row.destination_value,row.destination.bounds.width),
                        },
                    })
                })
                .collect::<Vec<_>>();
            json!({
                "width":width,
                "height":height,
                "compact":view.frame.compact,
                "requiredHeight":view.frame.required_height,
                "rowCount":view.row_count,
                "full":view.full,
                "statusText":view.status_text,
                "addRoutePresent":view.add_route.is_some(),
                "rowHeight":view.frame.rows[0].bounds.height,
                "firstRowLaneWidths":{
                    "source":first.source.bounds.width,
                    "via":first.via.bounds.width,
                    "destination":first.destination.bounds.width,
                    "depth":first.depth.bounds.width,
                    "remove":first.remove.bounds.width,
                },
                "firstRowLaneXs":{
                    "source":first.source.bounds.x,
                    "via":first.via.bounds.x,
                    "destination":first.destination.bounds.x,
                    "depth":first.depth.bounds.x,
                    "remove":first.remove.bounds.x,
                },
                "longestChoiceLabels":longest_rows,
                "rows":rows,
            })
        })
        .collect::<Vec<_>>();

    let output = json!({
        "fixture":"fw14-route-label-overflow",
        "schema":1,
        "source":"canonical rizz-vm matrix geometry/choice identity plus explicitly noncanonical reference glyph-width probes",
        "typographyBoundary":"published Forge contracts expose lane bounds and exact labels, but no font family, font size, glyph advance, padding, ellipsis or rasterization metrics; fitsLaneBounds comparisons use only declared constant logical-points-per-character probes and are not real text-layout truth",
        "denseFixture":{
            "routeCount":MATRIX_SECTION_MAX_ROWS,
            "slotOrder":"1..16 ascending",
            "depths":0.0,
            "sources":"canonical source order rotated by slot",
            "destinations":"canonical seven-destination order rotated by slot",
            "via":"present on even slots using canonical source identities rotated by slot; absent on odd slots",
        },
        "canonicalLabelInventory":{
            "sources":SOURCES,
            "sourceLongest":{"label":source_longest.0,"chars":source_longest.1},
            "sourceLongestTieLabels":source_longest_all.0,
            "viaLongest":{"label":via_longest.0,"chars":via_longest.1},
            "viaLongestTieLabels":via_longest_all.0,
            "destinations":destinations().iter().map(|descriptor| descriptor.key).collect::<Vec<_>>(),
            "destinationLongest":{"label":destination_longest.0,"chars":destination_longest.1},
            "destinationLongestTieLabels":destination_longest_all.0,
            "viaNoneValue":"none",
            "viaNoneLabel":"None",
            "addRouteLabel":"Add route",
            "removeRouteLabel":"Remove route",
        },
        "widthRows":width_rows,
        "unavailable":[
            "real overflow cannot be determined without host font metrics, padding, ellipsis and rasterization behavior",
            "caption-space-value probes are measurement stress strings only; the canonical contract does not mandate that captions and values are rendered as one line",
            "dense matrix geometry does not shrink hit targets even when labels overflow",
            "host parameter IDs and Studio/Astra layout are outside this fixture"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
