use officekit_markup::chart::{ChartSpace, StStyle, Style};
use officekit_markup::office_drawing_2007_8_2_chart;

use super::{
    ABSENT, Change, ChartColour, DEFAULT_SIZE, Element, Look, Place, Scheme, Strength, Themed,
    look, shade_tint, style_of, text,
};

/// No line, no fill or no effect.
const NO: Themed = themed(Strength::None, None);

/// The look of `element` under `style` at `place`, for a style of 1 to 48.
fn at(style: u8, element: Element, place: Place) -> Look {
    look(style, element, place).unwrap()
}

/// The colour of `name` with the place's change `place_change`.
const fn placed(name: Scheme, place_change: Option<Change>) -> ChartColour {
    ChartColour {
        change: None,
        name,
        place_change,
    }
}

/// A themed entry of `strength` in `colour`.
const fn themed(strength: Strength, colour: Option<ChartColour>) -> Themed {
    Themed { colour, strength }
}

/// The share of a colour that stays under the note's percent `percent`, in thousandths.
fn kept(percent: i32) -> u32 {
    u32::try_from(100_000 - percent.abs()).unwrap()
}

#[test]
fn an_axis_is_a_subtle_line_in_tx1_or_dk1_with_no_fill() {
    for (style, name) in [(1, Scheme::Tx1), (33, Scheme::Dk1), (41, Scheme::Dk1)] {
        let axis = at(style, Element::Axis, Place::NONE);
        assert_eq!(
            axis.line,
            themed(Strength::Subtle, Some(ChartColour::new(name, None))),
            "style {style}"
        );
        assert_eq!((axis.fill, axis.effect), (NO, NO), "style {style}");
    }
}

#[test]
fn a_chart_area_is_filled_bg1_lt1_or_dk1() {
    for (style, name) in [(1, Scheme::Bg1), (33, Scheme::Lt1), (41, Scheme::Dk1)] {
        assert_eq!(
            at(style, Element::ChartArea, Place::NONE).fill,
            themed(Strength::Subtle, Some(ChartColour::new(name, None))),
            "style {style}"
        );
    }
    // Table 2: the chart area's line is "Subtle" in a 75% tint of tx1 for styles 1 to 32 and
    // "No Line" for 41 to 48.
    assert_eq!(
        at(1, Element::ChartArea, Place::NONE).line,
        themed(
            Strength::Subtle,
            Some(ChartColour::new(Scheme::Tx1, Some(Change::Tint(75_000))))
        )
    );
    assert_eq!(at(41, Element::ChartArea, Place::NONE).line, NO);
}

#[test]
fn the_accent_pattern_gives_six_series_accent1_to_accent6_in_turn() {
    let accents = [
        Scheme::Accent1,
        Scheme::Accent2,
        Scheme::Accent3,
        Scheme::Accent4,
        Scheme::Accent5,
        Scheme::Accent6,
    ];
    for (index, name) in (0..6).zip(accents) {
        assert_eq!(
            at(2, Element::Fill2D, Place::new(index, 6)).fill,
            themed(Strength::Subtle, Some(placed(name, None))),
            "series {index}"
        );
    }
    // The design's sample: the third of three series.
    let third = at(2, Element::Fill2D, Place::new(2, 3));
    assert_eq!(
        third.fill.colour.map(|colour| colour.name),
        Some(Scheme::Accent3)
    );
}

#[test]
fn past_six_series_the_accents_repeat_with_each_set_tinted_or_shaded() {
    // Seven series make two sets; the note's formula over the sets counted from 1 gives the
    // first −70 + 140 × 1 / 3 and the second −70 + 140 × 2 / 3, in thousandths of a percent
    // rounded to the nearest: 46 666.67 is 46 667 and 93 333.33 is 93 333.
    let first: i32 = -70_000 + 46_667;
    let second: i32 = -70_000 + 93_333;
    assert_eq!(
        at(2, Element::Fill2D, Place::new(6, 7)).fill.colour,
        Some(placed(Scheme::Accent1, Some(Change::Tint(kept(second)))))
    );
    assert_eq!(
        at(2, Element::Fill2D, Place::new(0, 7)).fill.colour,
        Some(placed(Scheme::Accent1, Some(Change::Shade(kept(first)))))
    );
    // A pattern whose colours have their own change keeps it, and the set's comes after it:
    // pattern 1's second point is "55% tint of dk1".
    assert_eq!(
        at(1, Element::Fill2D, Place::new(7, 8)).fill.colour,
        Some(ChartColour {
            change: Some(Change::Tint(55_000)),
            name: Scheme::Dk1,
            place_change: Some(Change::Tint(kept(second))),
        })
    );
}

#[test]
fn a_single_accent_fades_from_a_shade_of_the_first_series_to_a_tint_of_the_last() {
    // Style 3 fades accent1. Series 0 of 5: −70 + 140 × 0 / 5 = −70, darkened by 70 percent;
    // series 4 of 5: −70 + 140 × 4 / 5 = 42, lightened by 42 percent.
    assert_eq!(
        at(3, Element::Fill2D, Place::new(0, 5)).fill.colour,
        Some(placed(Scheme::Accent1, Some(Change::Shade(kept(-70_000)))))
    );
    assert_eq!(
        at(3, Element::Fill2D, Place::new(4, 5)).fill.colour,
        Some(placed(
            Scheme::Accent1,
            Some(Change::Tint(kept(-70_000 + 140_000 * 4 / 5)))
        ))
    );
    // Lines for data points of style 3 fade the same colour.
    assert_eq!(
        at(3, Element::Line, Place::new(0, 5)).line.colour,
        Some(placed(Scheme::Accent1, Some(Change::Shade(kept(-70_000)))))
    );
}

#[test]
fn the_formula_gives_index_0_of_1_a_shade_of_70_percent() {
    assert_eq!(shade_tint(Place::new(0, 1)), -70_000_i32);
    assert_eq!(
        at(3, Element::Fill2D, Place::new(0, 1)).fill.colour,
        Some(placed(Scheme::Accent1, Some(Change::Shade(30_000))))
    );
    // The middle of the run is the colour itself, and a third is rounded to the nearest
    // thousandth: 140 × 1 / 3 = 46.6666… percent.
    assert_eq!(shade_tint(Place::new(1, 2)), 0_i32);
    assert_eq!(shade_tint(Place::new(1, 3)), 46_667_i32 - 70_000_i32);
    // A count not above the index is taken as the index plus one.
    assert_eq!(shade_tint(Place::new(3, 0)), shade_tint(Place::new(3, 4)));
}

#[test]
fn up_and_down_bars_of_style_11_follow_the_row_11_to_16_with_accent1() {
    let line = themed(Strength::Subtle, Some(ChartColour::new(Scheme::Tx1, None)));
    let effect = themed(Strength::Subtle, Some(ChartColour::new(Scheme::Dk1, None)));
    assert_eq!(
        at(11, Element::UpBars, Place::NONE),
        Look {
            effect,
            fill: themed(
                Strength::Subtle,
                Some(ChartColour::new(
                    Scheme::Accent1,
                    Some(Change::Tint(25_000))
                ))
            ),
            line,
            line_width: None,
        }
    );
    assert_eq!(
        at(11, Element::DownBars, Place::NONE),
        Look {
            effect,
            fill: themed(
                Strength::Subtle,
                Some(ChartColour::new(
                    Scheme::Accent1,
                    Some(Change::Shade(25_000))
                ))
            ),
            line,
            line_width: None,
        }
    );
    // The sixth style of the range takes accent6.
    assert_eq!(
        at(16, Element::DownBars, Place::NONE)
            .fill
            .colour
            .map(|colour| colour.name),
        Some(Scheme::Accent6)
    );
}

#[test]
fn a_line_for_data_points_of_style_2_has_the_width_factor_3() {
    let line = at(2, Element::Line, Place::new(1, 6));
    assert_eq!(line.line_width, Some(3));
    assert_eq!(
        line.line,
        themed(Strength::Subtle, Some(placed(Scheme::Accent2, None)))
    );
    assert_eq!((line.fill, line.effect), (NO, NO));
    assert_eq!(at(2, Element::Fill2D, Place::new(1, 6)).line_width, None);
    assert_eq!(at(25, Element::Line, Place::NONE).line_width, Some(7));
}

#[test]
fn the_title_is_120_percent_and_bold_an_axis_title_bold_and_a_legend_neither() {
    let title = text(2, Element::ChartTitle);
    assert_eq!((title.size_factor, title.bold), (120, true));
    let axis_title = text(2, Element::AxisTitle);
    assert_eq!((axis_title.size_factor, axis_title.bold), (100, true));
    let legend = text(2, Element::Legend);
    assert_eq!((legend.size_factor, legend.bold), (100, false));
    assert_eq!(legend.colour, Some(ChartColour::new(Scheme::Tx1, None)));
    assert_eq!(
        text(40, Element::Legend).colour,
        Some(ChartColour::new(Scheme::Dk1, None))
    );
    assert_eq!(text(0, Element::Legend).colour, None);
    assert_eq!(DEFAULT_SIZE, 10);
}

#[test]
fn a_style_outside_1_to_48_has_no_look() {
    for element in [Element::Axis, Element::Fill2D, Element::Walls] {
        assert_eq!(look(0, element, Place::NONE), None);
        assert_eq!(look(49, element, Place::NONE), None);
    }
    assert!(look(1, Element::Walls, Place::NONE).is_some());
    assert!(look(48, Element::Walls, Place::NONE).is_some());
}

#[test]
fn the_style_of_a_chart_space_is_its_c14_style_or_its_style() {
    let mut style = Style::default();
    style.val = Some(StStyle::from(String::from("2")));
    let mut microsoft = office_drawing_2007_8_2_chart::Style::default();
    microsoft.val = Some(Box::from("134"));
    let mut space = ChartSpace::default();
    assert_eq!(style_of(&space), None);
    space.style = Some(Box::new(style));
    assert_eq!(style_of(&space), Some(2));
    space.c14_style = Some(Box::new(microsoft));
    assert_eq!(style_of(&space), Some(134));
    // A c14:style outside 101 to 148 gives no style; c:style does.
    let mut outside = office_drawing_2007_8_2_chart::Style::default();
    outside.val = Some(Box::from("34"));
    space.c14_style = Some(Box::new(outside));
    assert_eq!(style_of(&space), Some(2));
}

#[test]
fn a_chart_with_no_style_takes_style_2() {
    assert_eq!(ABSENT, Some(2));
    let space = ChartSpace::default();
    let taken = style_of(&space).or(ABSENT).unwrap();
    assert_eq!(
        look(taken, Element::Axis, Place::NONE),
        look(2, Element::Axis, Place::NONE)
    );
}

/// The colour `name` with a tint of `share` thousandths of a percent.
const fn tinted(name: Scheme, share: u32) -> ChartColour {
    ChartColour::new(name, Some(Change::Tint(share)))
}

#[test]
fn an_axis_under_microsofts_styles_is_a_subtle_line_in_a_75_percent_tint() {
    // Axis & Major Gridlines: "75% tint of tx1" for 101 to 132, "75% tint of dk1" for 133 to 148.
    for (style, name) in [(102, Scheme::Tx1), (134, Scheme::Dk1)] {
        let axis = at(style, Element::Axis, Place::NONE);
        assert_eq!(
            axis.line,
            themed(Strength::Subtle, Some(tinted(name, 75_000))),
            "style {style}"
        );
        assert_eq!((axis.fill, axis.effect), (NO, NO), "style {style}");
        assert_eq!(
            at(style, Element::MajorGridlines, Place::NONE).line,
            axis.line
        );
    }
    assert_eq!(
        text(102, Element::Legend).colour,
        Some(tinted(Scheme::Tx1, 75_000))
    );
    assert_eq!(
        text(134, Element::AxisTitle).colour,
        Some(tinted(Scheme::Dk1, 75_000))
    );
}

#[test]
fn microsofts_minor_gridlines_and_other_lines_take_dk1() {
    // Minor Gridlines: "50% tint of dk1" for 133 to 140, "90% tint of dk1" for 141 to 148, where
    // the standard's 36 and 42 give tints of tx1.
    for (style, share) in [(136, 50_000), (142, 90_000)] {
        assert_eq!(
            at(style, Element::MinorGridlines, Place::NONE).line,
            themed(Strength::Subtle, Some(tinted(Scheme::Dk1, share))),
            "style {style}"
        );
        assert_eq!(
            at(style - 100, Element::MinorGridlines, Place::NONE).line,
            themed(Strength::Subtle, Some(tinted(Scheme::Tx1, share))),
            "style {style}"
        );
    }
    // Other Lines: "dk1" for 135 to 140, where the standard's 36 gives "25% shade of dk1".
    assert_eq!(
        at(136, Element::OtherLines, Place::NONE).line,
        themed(Strength::Subtle, Some(ChartColour::new(Scheme::Dk1, None)))
    );
    assert_eq!(
        at(36, Element::OtherLines, Place::NONE).line,
        themed(
            Strength::Subtle,
            Some(ChartColour::new(Scheme::Dk1, Some(Change::Shade(25_000))))
        )
    );
}

#[test]
fn the_plot_area_of_style_137_is_filled_a_20_percent_tint_of_accent3() {
    // Floor, Walls & Plot Area (2-D): "20% tint of accent1-6" for 135 to 140; 137 is the third.
    assert_eq!(
        at(137, Element::PlotArea2D, Place::NONE).fill,
        themed(Strength::Subtle, Some(tinted(Scheme::Accent3, 20_000)))
    );
    assert_eq!(
        at(37, Element::PlotArea2D, Place::NONE).fill,
        themed(
            Strength::Subtle,
            Some(ChartColour::new(Scheme::Accent3, None))
        )
    );
}

#[test]
fn the_line_of_data_points_of_style_133_is_a_92_5_percent_tint_of_dk1() {
    // Line Color or Pattern: "92.5% tint of dk1" for 133, where the standard's 33 gives "50% shade
    // of dk1".
    assert_eq!(
        at(133, Element::Fill2D, Place::new(0, 3)).line,
        themed(Strength::Subtle, Some(tinted(Scheme::Dk1, 92_500)))
    );
    assert_eq!(
        at(33, Element::Fill2D, Place::new(0, 3)).line,
        themed(
            Strength::Subtle,
            Some(ChartColour::new(Scheme::Dk1, Some(Change::Shade(50_000))))
        )
    );
}

#[test]
fn an_element_no_exception_names_looks_the_same_under_microsofts_style() {
    let elements = [
        Element::AxisTitle,
        Element::ChartArea,
        Element::ChartTitle,
        Element::DataLabels,
        Element::DataTable,
        Element::DownBars,
        Element::Legend,
        Element::Line,
        Element::Marker,
        Element::PlotArea3D,
        Element::TrendlineLabels,
        Element::UpBars,
    ];
    for style in 1..=48 {
        for element in elements {
            for place in [Place::NONE, Place::new(7, 9)] {
                assert_eq!(
                    look(style + 100, element, place),
                    look(style, element, place),
                    "style {style}, {element:?}"
                );
            }
        }
    }
}

#[test]
fn the_title_where_the_chart_states_no_size_is_12_points_under_2_and_18_under_102() {
    // 10 points times 120 percent under the standard's style; 18 points under Microsoft's.
    assert_eq!(
        text(2, Element::ChartTitle).default_size,
        DEFAULT_SIZE * 120 / 100
    );
    assert_eq!(text(2, Element::ChartTitle).default_size, 12);
    assert_eq!(text(102, Element::ChartTitle).default_size, 18);
    for style in [2, 102] {
        for element in [Element::AxisTitle, Element::Legend, Element::DataLabels] {
            assert_eq!(text(style, element).default_size, 10, "style {style}");
        }
        let title = text(style, Element::ChartTitle);
        assert_eq!((title.size_factor, title.bold), (120, true));
    }
}

#[test]
fn a_style_outside_1_to_48_and_101_to_148_has_no_look() {
    for style in [0, 49, 100, 149] {
        for element in [Element::Axis, Element::Fill2D, Element::Walls] {
            assert_eq!(look(style, element, Place::NONE), None, "style {style}");
        }
        assert_eq!(text(style, Element::Legend).colour, None);
    }
    assert!(look(101, Element::Walls, Place::NONE).is_some());
    assert!(look(148, Element::Walls, Place::NONE).is_some());
}

#[test]
fn the_style_of_a_chart_space_with_c14_style_134_and_c_style_34_is_134() {
    let mut style = Style::default();
    style.val = Some(StStyle::from(String::from("34")));
    let mut microsoft = office_drawing_2007_8_2_chart::Style::default();
    microsoft.val = Some(Box::from("134"));
    let mut space = ChartSpace::default();
    space.style = Some(Box::new(style));
    space.c14_style = Some(Box::new(microsoft));
    let taken = style_of(&space).unwrap();
    assert_eq!(taken, 134);
    assert_eq!(
        look(taken, Element::Axis, Place::NONE).unwrap().line.colour,
        Some(tinted(Scheme::Dk1, 75_000))
    );
}
