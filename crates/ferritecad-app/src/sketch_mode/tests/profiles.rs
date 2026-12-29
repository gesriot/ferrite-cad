// SPDX-License-Identifier: MIT
use super::*;
use crate::sketch_mode::profiles::Fields;

#[test]
fn two_picks_form_one_undo_step_even_with_rules() {
    for (tool, count) in [(Tool::Slot, 4), (Tool::Polygon, 5)] {
        let mut fields = Fields::default();
        fields.sides.replace_range(.., "5");
        let mut d = empty();
        d.tool = tool;
        fields.click(&mut d, point(2., 3.));
        fields.click(&mut d, point(2., 3.));
        assert!(d.pending.is_some());
        assert!(d.undo.is_empty());
        assert!(!d.message.is_empty());
        fields.click(&mut d, point(8., 11.));
        assert!(d.message.is_empty(), "{}", d.message);
        assert!(d.pending.is_none());
        assert_eq!(d.undo.len(), 1);
        assert_eq!(
            d.state.curves.iter().filter(|c| !c.construction).count(),
            count
        );
        if ferritecad_eval::solver_available() {
            let report = d.state.report.as_ref().expect("solved");
            assert!(report.redundant().is_empty());
            assert_eq!(report.degrees_of_freedom(), 3);
            let dimensions = d
                .state
                .constraints
                .iter()
                .filter_map(|c| draft::dimension(c).map(|(_, value)| (c.id, value.value())))
                .collect::<Vec<_>>();
            assert_eq!(dimensions.len(), if tool == Tool::Slot { 2 } else { 1 });
            for (id, value) in dimensions {
                d.set_value(id, &(10. * value).to_string());
                assert!(d.message.is_empty(), "{}", d.message);
                assert_eq!(d.undo.len(), 2);
                d.history(true);
            }
        } else {
            assert!(d.state.constraints.is_empty());
        }
        d.history(true);
        assert!(d.state.curves.is_empty());
        assert!(d.state.constraints.is_empty());
        d.history(false);
        assert_eq!(
            d.state.curves.iter().filter(|c| !c.construction).count(),
            count
        );
    }
}

#[test]
fn construction_applies_to_the_whole_slot() {
    let mut d = empty();
    d.tool = Tool::Slot;
    d.construction = true;
    for p in [point(-2., -1.), point(-8., 11.)] {
        Fields::default().click(&mut d, p);
    }
    assert_eq!(d.state.curves.len(), 4);
    assert!(d.state.curves.iter().all(|c| c.construction));
}

#[test]
fn invalid_dimensions_and_coincident_picks_refuse_before_insertion() {
    use ferritecad_document::SketchProfile;
    let center = point(0., 0.);
    let other = point(3., 4.);
    for width in [0., -2., f64::NAN, f64::INFINITY] {
        assert!(SketchProfile::slot(center, other, width).is_err());
    }
    assert!(SketchProfile::slot(center, center, 5.).is_err());
    assert!(SketchProfile::polygon(center, center, 3, true).is_err());
    for n in 0..3 {
        assert!(SketchProfile::polygon(center, other, n, false).is_err());
    }
}
