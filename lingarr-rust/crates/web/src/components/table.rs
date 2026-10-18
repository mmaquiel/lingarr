//! Table, sortable header cell and pagination (01 M1 "Page x of y / n items", T1).

use super::icons::{Icon, IconKind};
use leptos::prelude::*;

/// A styled `<table>`; put `<thead>`/`<tbody>` inside.
#[component]
pub fn Table(children: Children) -> impl IntoView {
    view! {
        <div class="w-full overflow-x-auto">
            <table class="w-full border-collapse text-left text-sm [&_td]:px-4 [&_td]:py-2 \
                          [&_th]:px-4 [&_th]:py-2 [&_thead]:border-b [&_thead]:border-accent \
                          [&_tbody_tr]:border-b [&_tbody_tr]:border-accent/40">
                {children()}
            </table>
        </div>
    }
}

/// Sort column and direction of a list query (`orderBy`, `ascending`; 02 §Media).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortState {
    pub order_by: String,
    pub ascending: bool,
}

impl SortState {
    pub fn new(order_by: impl Into<String>, ascending: bool) -> Self {
        Self {
            order_by: order_by.into(),
            ascending,
        }
    }

    /// Clicking a column: the same column flips direction, another one sorts ascending.
    pub fn toggled(&self, field: &str) -> Self {
        if self.order_by == field {
            Self::new(field, !self.ascending)
        } else {
            Self::new(field, true)
        }
    }
}

/// A `<th>` that sorts by `field` when clicked.
#[component]
pub fn SortHeader(
    #[prop(into)] label: String,
    field: &'static str,
    sort: RwSignal<SortState>,
) -> impl IntoView {
    let indicator = move || {
        sort.with(|s| {
            (s.order_by == field).then(|| {
                let kind = if s.ascending {
                    IconKind::ChevronUp
                } else {
                    IconKind::ChevronDown
                };
                view! { <Icon kind=kind class="h-3 w-3" /> }
            })
        })
    };
    view! {
        <th class="cursor-pointer select-none" on:click=move |_| sort.update(|s| *s = s.toggled(field))>
            <span class="inline-flex items-center gap-1">{label}{indicator}</span>
        </th>
    }
}

/// Number of pages for a total (at least 1).
pub fn total_pages(total_count: i64, page_size: i32) -> i64 {
    if page_size <= 0 {
        return 1;
    }
    ((total_count + i64::from(page_size) - 1) / i64::from(page_size)).max(1)
}

/// "Page x of y / n items" with previous/next buttons. `page` is 1-based.
#[component]
pub fn Pagination(
    page: RwSignal<i32>,
    #[prop(into)] total_count: Signal<i64>,
    #[prop(into)] page_size: Signal<i32>,
) -> impl IntoView {
    let pages = move || total_pages(total_count.get(), page_size.get());
    let can_prev = move || page.get() > 1;
    let can_next = move || i64::from(page.get()) < pages();
    view! {
        <div class="flex items-center justify-between gap-4 py-2 text-sm">
            <span>
                {move || format!("Page {} of {} / {} items", page.get(), pages(), total_count.get())}
            </span>
            <div class="flex gap-2">
                <button
                    type="button"
                    class="rounded-md border border-accent p-1 disabled:opacity-40"
                    title="Previous page"
                    disabled=move || !can_prev()
                    on:click=move |_| page.update(|p| *p = (*p - 1).max(1))
                >
                    <Icon kind=IconKind::ChevronLeft />
                </button>
                <button
                    type="button"
                    class="rounded-md border border-accent p-1 disabled:opacity-40"
                    title="Next page"
                    disabled=move || !can_next()
                    on:click=move |_| page.update(|p| *p += 1)
                >
                    <Icon kind=IconKind::ChevronRight />
                </button>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 01 M1: "Page x of y" with the fixed server page size of 20.
    #[test]
    fn page_counts() {
        assert_eq!(total_pages(0, 20), 1);
        assert_eq!(total_pages(20, 20), 1);
        assert_eq!(total_pages(21, 20), 2);
        assert_eq!(total_pages(5, 0), 1);
    }

    // 01 M1 / T1: sort by a column, asc/desc.
    #[test]
    fn sort_toggle() {
        let s = SortState::new("CreatedAt", false);
        assert_eq!(s.toggled("CreatedAt"), SortState::new("CreatedAt", true));
        assert_eq!(s.toggled("Title"), SortState::new("Title", true));
    }
}
