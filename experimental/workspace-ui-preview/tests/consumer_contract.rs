//! The preview's owned, 'static hosts exercise the widgets. Studio's mixer
//! and automation navigator instead dispatch through short-lived borrows and
//! paint their own rows. Compile those consumer contracts against the real
//! modules, independently of the producer's preview fixtures. Keep literals
//! exhaustive: adding a required field must prompt a review of both adapters.

#[path = "../../rune/src/studio/workspace_ui/automation_list.rs"]
pub mod automation_list;
#[path = "../../rune/src/design.rs"]
pub mod design;
#[path = "../../rune/src/studio/workspace_ui/label_fit.rs"]
pub mod label_fit;
#[path = "../../rune/src/studio/workspace_ui/meter_detail.rs"]
pub mod meter_detail;

use automation_list::{
    dispatch_automation_list, AutomationLane, AutomationListAction, AutomationListHost,
    AutomationListIntent, AutomationListModel, AutomationListUi,
};
use meter_detail::{
    db_text, dispatch_meter_detail, MeterDetailAction, MeterDetailHost, MeterDetailIntent,
    MeterDetailModel, MeterDetailUi, MeterStatus, SideMeters,
};

struct Borrowed<'a, M, U> {
    model: &'a M,
    ui: &'a mut U,
    delivered: Vec<String>,
}

impl MeterDetailHost for Borrowed<'_, MeterDetailModel, MeterDetailUi> {
    fn meter_detail_ui(&self) -> &MeterDetailUi {
        self.ui
    }
    fn meter_detail_ui_mut(&mut self) -> &mut MeterDetailUi {
        self.ui
    }
    fn meter_detail_model(&self, key: &str) -> Option<&MeterDetailModel> {
        (self.model.key == key).then_some(self.model)
    }
    fn emit_meter_detail(&mut self, intent: MeterDetailIntent) {
        let MeterDetailIntent::PeakHoldReset { meter, .. } = intent;
        self.delivered.push(meter);
    }
}

#[test]
fn mixer_reads_two_sides_but_resets_one_snapshot() {
    let snapshot = MeterDetailModel {
        key: "track-9".into(),
        channel: "track-9".into(),
        status: MeterStatus::Live,
        left: SideMeters {
            peak_db: Some(-3.),
            hold_db: Some(-1.),
            rms_db: Some(-18.),
        },
        right: SideMeters {
            peak_db: Some(f32::NEG_INFINITY),
            hold_db: None,
            rms_db: None,
        },
        muted: true,
        gain_reduction_db: None,
        revision: 9,
    };
    assert_eq!(db_text(snapshot.left.peak_db), "-3.0 dBFS");
    assert_eq!(db_text(snapshot.right.peak_db), "-inf dBFS (silence)");
    assert_eq!(db_text(snapshot.right.rms_db), "unavailable");
    let mut host = Borrowed {
        model: &snapshot,
        ui: &mut MeterDetailUi::default(),
        delivered: Vec::new(),
    };
    let reset = |revision| MeterDetailAction::Reset {
        meter: snapshot.key.clone(),
        revision,
    };
    dispatch_meter_detail(&mut host, reset(8));
    assert!(host.delivered.is_empty());
    dispatch_meter_detail(&mut host, reset(snapshot.revision));
    assert_eq!(host.delivered, ["track-9"]);
}

impl AutomationListHost for Borrowed<'_, AutomationListModel, AutomationListUi> {
    fn automation_list_ui(&self) -> &AutomationListUi {
        self.ui
    }
    fn automation_list_ui_mut(&mut self) -> &mut AutomationListUi {
        self.ui
    }
    fn automation_list_model(&self, key: &str) -> Option<&AutomationListModel> {
        (self.model.key == key).then_some(self.model)
    }
    fn emit_automation_list(&mut self, intent: AutomationListIntent) {
        let AutomationListIntent::Reveal { lane, .. } = intent;
        self.delivered.push(lane);
    }
}

#[test]
fn navigator_click_and_confirm_reveal_the_same_filtered_lane() {
    let catalog = AutomationListModel {
        key: "navigator".into(),
        revision: 3,
        lanes: ["Bass", "Lead"]
            .map(|track| AutomationLane {
                lane_id: format!("{track}-gain"),
                track: track.into(),
                device: None,
                parameter: "Gain".into(),
                writable: false,
                readable: true,
                bypassable: false,
                bypassed: false,
                has_data: true,
                selected_range: None,
            })
            .into(),
    };
    let mut host = Borrowed {
        model: &catalog,
        ui: &mut AutomationListUi::default(),
        delivered: Vec::new(),
    };
    host.ui.search_edit.replace_text("lead");
    let rows = automation_list::matches(&catalog, &host.ui.search_edit.text);
    assert_eq!(rows.len(), 1);
    dispatch_automation_list(
        &mut host,
        AutomationListAction::SelectRow {
            list: catalog.key.clone(),
            lane: rows[0].lane_id.clone(),
            revision: catalog.revision,
        },
    );
    assert_eq!(host.ui.cursor, Some(0));
    dispatch_automation_list(
        &mut host,
        AutomationListAction::Confirm {
            list: catalog.key.clone(),
            revision: catalog.revision,
        },
    );
    assert_eq!(host.delivered, ["Lead-gain", "Lead-gain"]);
}
