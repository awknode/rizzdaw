use rizz_core::{DeviceId, TrackId};
use rizz_vm::forge::control::{
    ROTARY_CONTROL_COMPACT_SIZE, ROTARY_CONTROL_EXPANDED_SIZE, ROTARY_CONTROL_MINIMUM_SIZE,
};
use rizz_vm::forge::embedding::{EMBEDDING_PREFERENCE, physical_to_logical_points};
use rizz_vm::forge::envelope::{
    ENVELOPE_ADSR_COMPACT_PREVIEW_HEIGHT, ENVELOPE_ADSR_COMPACT_WIDTH, ENVELOPE_ADSR_CURVE_SPACING,
    ENVELOPE_ADSR_EXPANDED_PREVIEW_HEIGHT, ENVELOPE_ADSR_MINIMUM_WIDTH,
    ENVELOPE_ADSR_PREVIEW_POINTS, ENVELOPE_ADSR_RETRIGGER_HEIGHT, ENVELOPE_ADSR_SPACING,
    ENVELOPE_ADSR_STATUS_HEIGHT, ENVELOPE_ADSR_TITLE_HEIGHT, envelope_adsr_frame,
    envelope_adsr_required_height, envelope_adsr_view,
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

fn draft() -> Result<Draft, String> {
    Draft::new(target(), json!({"version":1,"set":{},"route":[]}))
}

fn fit_tier(width: f32, height: f32) -> (&'static str, &'static str, Option<f32>) {
    if !width.is_finite() || !height.is_finite() {
        return (
            "unsupported-invalid-extent",
            "reject non-finite host extent",
            None,
        );
    }
    if width < ENVELOPE_ADSR_MINIMUM_WIDTH {
        return (
            "unsupported-narrow",
            "do not shrink hit targets; host needs horizontal scroll, pagination or a separately designed narrow surface",
            None,
        );
    }
    let compact = width < ENVELOPE_ADSR_COMPACT_WIDTH;
    let required = envelope_adsr_required_height(compact);
    if height >= required {
        if compact {
            (
                "compact-full",
                "canonical compact section fits without vertical scrolling",
                Some(required),
            )
        } else {
            (
                "expanded-full",
                "canonical expanded section fits without vertical scrolling",
                Some(required),
            )
        }
    } else if compact {
        (
            "compact-scroll",
            "canonical width but insufficient height; host must preserve geometry and scroll or allocate height",
            Some(required),
        )
    } else {
        (
            "expanded-scroll",
            "canonical width but insufficient height; host must preserve geometry and scroll or allocate height",
            Some(required),
        )
    }
}

fn width_probe(width: f32) -> Value {
    let compact_required = envelope_adsr_required_height(true);
    let expanded_required = envelope_adsr_required_height(false);
    let required = if width < ENVELOPE_ADSR_COMPACT_WIDTH {
        compact_required
    } else {
        expanded_required
    };
    match envelope_adsr_frame(width, required) {
        Ok(frame) => {
            let adsr_right = frame
                .adsr_control_bounds
                .iter()
                .map(|bounds| bounds.right())
                .fold(0.0f32, f32::max);
            let curve_right = frame
                .curve_control_bounds
                .iter()
                .map(|bounds| bounds.right())
                .fold(0.0f32, f32::max);
            let curve_bottom = frame
                .curve_control_bounds
                .iter()
                .map(|bounds| bounds.bottom())
                .fold(0.0f32, f32::max);
            let adsr_bottom = frame
                .adsr_control_bounds
                .iter()
                .map(|bounds| bounds.bottom())
                .fold(0.0f32, f32::max);
            let reset_right = frame.reset_bounds.right();
            json!({
                "width":width,
                "mode":if frame.compact {"compact"} else {"expanded"},
                "accepted":true,
                "requiredHeight":frame.required_height,
                "previewHeight":frame.preview_bounds.height,
                "controlWidth":frame.adsr_control_bounds[0].width,
                "controlHeight":frame.adsr_control_bounds[0].height,
                "adsrRowRight":adsr_right,
                "adsrRowWidthSlack":width-adsr_right,
                "curveRowRight":curve_right,
                "curveRowWidthSlack":width-curve_right,
                "adsrRowBottom":adsr_bottom,
                "curveRowBottom":curve_bottom,
                "curveBottomToRequiredBottomGap":frame.required_height-curve_bottom,
                "retriggerResetBottom":frame.retrigger_bounds.bottom(),
                "retriggerResetRight":reset_right,
                "retriggerResetWidthSlack":width-reset_right,
                "retriggerWidth":frame.retrigger_bounds.width,
                "resetWidth":frame.reset_bounds.width,
                "retriggerResetHeight":frame.retrigger_bounds.height,
                "adsrXs":frame.adsr_control_bounds.map(|bounds| bounds.x),
                "curveXs":frame.curve_control_bounds.map(|bounds| bounds.x),
            })
        }
        Err(error) => json!({
            "width":width,
            "accepted":false,
            "error":error,
        }),
    }
}

fn height_probe(width: f32, height: f32) -> Value {
    match envelope_adsr_frame(width, height) {
        Ok(frame) => json!({
            "width":width,
            "height":height,
            "accepted":true,
            "mode":if frame.compact {"compact"} else {"expanded"},
            "requiredHeight":frame.required_height,
        }),
        Err(error) => json!({
            "width":width,
            "height":height,
            "accepted":false,
            "error":error,
        }),
    }
}

fn section_witness(draft: &Draft, n: usize, width: f32, height: f32) -> Result<Value, String> {
    let view = envelope_adsr_view(draft, n, width, height)?;
    let control_rows = |controls: &[rizz_vm::forge::envelope::EnvelopeAdsrScalarView]| {
        controls
            .iter()
            .map(|control| {
                json!({
                    "key":control.key,
                    "caption":control.caption,
                    "focusOrder":control.focus_order,
                    "bounds":control.bounds,
                    "keyboardStep":control.keyboard_step,
                    "keyboardFineStep":control.keyboard_fine_step,
                })
            })
            .collect::<Vec<_>>()
    };
    Ok(json!({
        "number":view.number,
        "title":view.title,
        "width":width,
        "height":height,
        "compact":view.frame.compact,
        "requiredHeight":view.frame.required_height,
        "previewBounds":view.preview.bounds,
        "previewPointCount":view.preview.samples.len(),
        "previewHandleCount":view.preview.handles.len(),
        "adsrControls":control_rows(&view.adsr_controls),
        "curveControls":control_rows(&view.curve_controls),
        "retrigger":{
            "key":view.retrigger.key,
            "value":view.retrigger.value,
            "choices":view.retrigger.choices,
            "focusOrder":view.retrigger.focus_order,
            "bounds":view.retrigger.bounds,
        },
        "reset":{
            "focusOrder":view.reset.focus_order,
            "bounds":view.reset.bounds,
            "enabled":view.reset.enabled,
        },
    }))
}

fn main() -> Result<(), String> {
    let compact_required = envelope_adsr_required_height(true);
    let expanded_required = envelope_adsr_required_height(false);
    let probes = [279.0, 280.0, 559.0, 560.0, 640.0, 768.0, 960.0]
        .into_iter()
        .map(width_probe)
        .collect::<Vec<_>>();
    let height_probes = [
        height_probe(280.0, compact_required - 1.0),
        height_probe(280.0, compact_required),
        height_probe(559.0, compact_required),
        height_probe(560.0, expanded_required - 1.0),
        height_probe(560.0, expanded_required),
    ];

    let mut scale_scenarios = Vec::new();
    for scale in [1.0f32, 1.25, 1.5, 2.0] {
        let width = physical_to_logical_points(960.0, Some(scale)).expect("finite width");
        let height = physical_to_logical_points(1080.0, Some(scale)).expect("finite height");
        let (tier, action, required) = fit_tier(width, height);
        scale_scenarios.push(json!({
            "display":"1920x1080 physical, two-column split host",
            "scaleFactor":scale,
            "physicalWidth":960.0,
            "physicalHeight":1080.0,
            "logicalWidth":width,
            "logicalHeight":height,
            "mode":if width < ENVELOPE_ADSR_COMPACT_WIDTH {"compact"} else {"expanded"},
            "requiredHeight":required,
            "fitTier":tier,
            "hostAction":action,
        }));
    }

    let mut fit_tiers = Vec::new();
    for (width, height) in [
        (960.0, 1080.0),
        (640.0, 720.0),
        (480.0, 540.0),
        (559.0, 389.0),
        (560.0, 453.0),
        (279.0, 1080.0),
    ] {
        let (tier, action, required) = fit_tier(width, height);
        fit_tiers.push(json!({
            "width":width,
            "height":height,
            "requiredHeight":required,
            "fitTier":tier,
            "hostAction":action,
        }));
    }

    let draft = draft()?;
    let mut sections = Vec::new();
    for n in [1usize, 2] {
        sections.push(section_witness(&draft, n, 280.0, compact_required)?);
        sections.push(section_witness(&draft, n, 560.0, expanded_required)?);
    }

    let output = json!({
        "fixture":"fw13-envelope-fit-tiers",
        "schema":1,
        "source":"published rizz-vm envelope/rotary/embedding geometry APIs only; no Studio or application layout inspection",
        "publishedConstants":{
            "minimumWidth":ENVELOPE_ADSR_MINIMUM_WIDTH,
            "compactBreakpointWidth":ENVELOPE_ADSR_COMPACT_WIDTH,
            "compactModeRule":"width < 560 is compact; exactly 560 is expanded",
            "compactRequiredHeight":compact_required,
            "expandedRequiredHeight":expanded_required,
            "titleHeight":ENVELOPE_ADSR_TITLE_HEIGHT,
            "statusHeight":ENVELOPE_ADSR_STATUS_HEIGHT,
            "compactPreviewHeight":ENVELOPE_ADSR_COMPACT_PREVIEW_HEIGHT,
            "expandedPreviewHeight":ENVELOPE_ADSR_EXPANDED_PREVIEW_HEIGHT,
            "spacing":ENVELOPE_ADSR_SPACING,
            "curveSpacing":ENVELOPE_ADSR_CURVE_SPACING,
            "retriggerHeight":ENVELOPE_ADSR_RETRIGGER_HEIGHT,
            "previewPoints":ENVELOPE_ADSR_PREVIEW_POINTS,
            "rotaryMinimumSize":{"width":ROTARY_CONTROL_MINIMUM_SIZE.width,"height":ROTARY_CONTROL_MINIMUM_SIZE.height},
            "rotaryCompactSize":{"width":ROTARY_CONTROL_COMPACT_SIZE.width,"height":ROTARY_CONTROL_COMPACT_SIZE.height},
            "rotaryExpandedSize":{"width":ROTARY_CONTROL_EXPANDED_SIZE.width,"height":ROTARY_CONTROL_EXPANDED_SIZE.height},
            "compactControlMarginAboveMinimum":{
                "width":ROTARY_CONTROL_COMPACT_SIZE.width-ROTARY_CONTROL_MINIMUM_SIZE.width,
                "height":ROTARY_CONTROL_COMPACT_SIZE.height-ROTARY_CONTROL_MINIMUM_SIZE.height,
            },
            "expandedControlMarginAboveMinimum":{
                "width":ROTARY_CONTROL_EXPANDED_SIZE.width-ROTARY_CONTROL_MINIMUM_SIZE.width,
                "height":ROTARY_CONTROL_EXPANDED_SIZE.height-ROTARY_CONTROL_MINIMUM_SIZE.height,
            },
            "embeddingPreferredLogicalSize":{"width":EMBEDDING_PREFERENCE.preferred_logical_size.width,"height":EMBEDDING_PREFERENCE.preferred_logical_size.height},
            "embeddingMinimumLogicalSize":{"width":EMBEDDING_PREFERENCE.minimum_logical_size.width,"height":EMBEDDING_PREFERENCE.minimum_logical_size.height},
        },
        "widthProbes":probes,
        "heightProbes":height_probes,
        "split1080pScaleScenarios":scale_scenarios,
        "fitTierExamples":fit_tiers,
        "envSectionWitnesses":sections,
        "proposedFitTiers":[
            {"tier":"expanded-full","widthDomain":"width >= 560","heightDomain":"height >= 454","hostAction":"use canonical expanded frame"},
            {"tier":"expanded-scroll","widthDomain":"width >= 560","heightDomain":"height < 454","hostAction":"preserve geometry and scroll or allocate height"},
            {"tier":"compact-full","widthDomain":"280 <= width < 560","heightDomain":"height >= 390","hostAction":"use canonical compact frame"},
            {"tier":"compact-scroll","widthDomain":"280 <= width < 560","heightDomain":"height < 390","hostAction":"preserve geometry and scroll or allocate height"},
            {"tier":"unsupported-narrow","widthDomain":"width < 280","heightDomain":"any","hostAction":"do not shrink hit targets; use horizontal scrolling, pagination or a separately designed narrow surface"},
            {"tier":"unsupported-invalid-extent","widthDomain":"non-finite","heightDomain":"non-finite","hostAction":"reject host extent"}
        ],
        "unavailable":[
            "these are fit measurements and host-policy proposals only; no Studio/Astra layout fix is implemented here",
            "the published envelope contract has no independent platform accessibility minimum for choice or reset lanes beyond their exact canonical bounds",
            "widths below280 have no canonical ENV1/ENV2 frame in the published API",
            "physical 1080p split-host results depend on host scale negotiation; the fixture measures canonical logical outcomes at scale factors 1,1.25,1.5 and2"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
