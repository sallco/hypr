use crate::ui;
use gtk::{glib, prelude::*};
use std::{cell::Cell, rc::Rc};

const MONTHS: [&str; 12] = [
    "Enero",
    "Febrero",
    "Marzo",
    "Abril",
    "Mayo",
    "Junio",
    "Julio",
    "Agosto",
    "Septiembre",
    "Octubre",
    "Noviembre",
    "Diciembre",
];

#[derive(Clone, Copy, PartialEq)]
struct Day {
    year: i32,
    month: i32,
    day: i32,
}

impl Day {
    fn today() -> Self {
        let now = glib::DateTime::now_local().expect("current local date");
        Self {
            year: now.year(),
            month: now.month(),
            day: now.day_of_month(),
        }
    }

    fn shift(self, delta: i32) -> Self {
        let index = self.year * 12 + self.month - 1 + delta;
        let (year, month) = (index.div_euclid(12), index.rem_euclid(12) + 1);
        if !(1..=9999).contains(&year) {
            return self;
        }
        let day = self.day.min(days_in_month(year, month));
        Self { year, month, day }
    }
}

fn days_in_month(year: i32, month: i32) -> i32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

pub fn build(window: &gtk::ApplicationWindow, panel: &gtk::Box) {
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let title = ui::label("", "month");
    header.append(&title);
    let previous = ui::icon("go-previous-symbolic", "Mes anterior");
    let next = ui::icon("go-next-symbolic", "Mes siguiente");
    header.append(&previous);
    header.append(&next);
    panel.append(&header);
    let grid = gtk::Grid::builder()
        .column_homogeneous(true)
        .row_homogeneous(true)
        .column_spacing(5)
        .row_spacing(2)
        .build();
    for (col, day) in ["L", "M", "X", "J", "V", "S", "D"].into_iter().enumerate() {
        let label = gtk::Label::new(Some(day));
        label.set_widget_name("weekday");
        grid.attach(&label, col as i32, 0, 1, 1);
    }
    panel.append(&grid);
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let summary = ui::label("", "chosen");
    let reset = gtk::Button::with_label("Hoy");
    reset.set_widget_name("reset");
    footer.append(&summary);
    footer.append(&reset);
    panel.append(&footer);

    let selected = Rc::new(Cell::new(Day::today()));
    let cells: Vec<_> = (0..42)
        .map(|i| {
            let cell = gtk::Button::new();
            grid.attach(&cell, i % 7, 1 + i / 7, 1, 1);
            cell
        })
        .collect();
    // Weak references avoid a reference cycle between the cells and their handlers.
    let weak_cells: Vec<_> = cells.iter().map(|cell| cell.downgrade()).collect();
    let render = Rc::new({
        let selected = selected.clone();
        move |value: Day| {
            selected.set(value);
            let first = glib::DateTime::new(
                &glib::TimeZone::utc(),
                value.year,
                value.month,
                1,
                12,
                0,
                0.0,
            )
            .expect("valid calendar month")
            .day_of_week()
                - 1;
            let days = days_in_month(value.year, value.month);
            let today = Day::today();
            title.set_text(&format!(
                "{} {}",
                MONTHS[(value.month - 1) as usize],
                value.year
            ));
            summary.set_text(&format!(
                "{:02} / {:02} / {:04}",
                value.day, value.month, value.year
            ));
            for (i, cell) in weak_cells.iter().enumerate() {
                let Some(cell) = cell.upgrade() else { continue };
                let day = i as i32 - first + 1;
                let exists = (1..=days).contains(&day);
                cell.set_visible(exists);
                if exists {
                    cell.set_label(&day.to_string());
                    cell.set_widget_name(if day == value.day {
                        "selected"
                    } else if (Day { day, ..value }) == today {
                        "today"
                    } else {
                        "day"
                    });
                }
            }
        }
    });
    for cell in cells {
        let (render, selected) = (render.clone(), selected.clone());
        cell.connect_clicked(move |cell| {
            if let Some(day) = cell.label().and_then(|s| s.parse().ok()) {
                render(Day {
                    day,
                    ..selected.get()
                });
            }
        });
    }
    for (button, delta) in [(previous, -1), (next, 1)] {
        let (render, selected) = (render.clone(), selected.clone());
        button.connect_clicked(move |_| render(selected.get().shift(delta)));
    }
    let render_today = render.clone();
    reset.connect_clicked(move |_| render_today(Day::today()));
    let scroll = gtk::EventControllerScroll::new(
        gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE,
    );
    let render_scroll = render.clone();
    scroll.connect_scroll(move |_, _, dy| {
        if dy != 0.0 {
            render_scroll(selected.get().shift(dy.signum() as i32));
        }
        glib::Propagation::Stop
    });
    panel.add_controller(scroll);
    render(Day::today());
    window.connect_map(move |_| render(Day::today()));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn month_end_clamps_and_wraps() {
        assert!(
            (Day {
                year: 2024,
                month: 1,
                day: 31
            })
            .shift(1)
                == (Day {
                    year: 2024,
                    month: 2,
                    day: 29
                })
        );
        assert!(
            (Day {
                year: 2026,
                month: 12,
                day: 31
            })
            .shift(1)
                == (Day {
                    year: 2027,
                    month: 1,
                    day: 31
                })
        );
    }
}
