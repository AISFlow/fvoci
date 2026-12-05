<!-- fvoci: formats the month as a calendar date, without the time zone of the device, because a month of the calendar has none and only `src/lib/regional.ts` reads the device's. -->
<script lang="ts">
	import { DateFormatter, type DateValue } from "@internationalized/date";
	import RangeCalendarMonthSelect from "./range-calendar-month-select.svelte";
	import RangeCalendarYearSelect from "./range-calendar-year-select.svelte";
	import type RangeCalendar from "./range-calendar.svelte";
	import type { ComponentProps } from "svelte";

	let {
		captionLayout,
		months,
		monthFormat,
		years,
		yearFormat,
		month,
		locale,
		placeholder = $bindable(),
		monthIndex = 0,
	}: {
		captionLayout: ComponentProps<typeof RangeCalendar>["captionLayout"];
		months: ComponentProps<typeof RangeCalendarMonthSelect>["months"];
		monthFormat: ComponentProps<typeof RangeCalendarMonthSelect>["monthFormat"];
		years: ComponentProps<typeof RangeCalendarYearSelect>["years"];
		yearFormat: ComponentProps<typeof RangeCalendarYearSelect>["yearFormat"];
		month: DateValue;
		placeholder: DateValue | undefined;
		locale: string;
		monthIndex: number;
	} = $props();

	// A month of the calendar is a calendar date: it is formatted as one, in UTC,
	// and the time zone of the device is not asked.
	function formatYear(date: DateValue) {
		const dateObj = date.toDate("UTC");
		if (typeof yearFormat === "function") return yearFormat(dateObj.getUTCFullYear());
		return new DateFormatter(locale, { year: yearFormat, timeZone: "UTC" }).format(dateObj);
	}

	function formatMonth(date: DateValue) {
		const dateObj = date.toDate("UTC");
		if (typeof monthFormat === "function") return monthFormat(dateObj.getUTCMonth() + 1);
		return new DateFormatter(locale, { month: monthFormat, timeZone: "UTC" }).format(dateObj);
	}
</script>

{#snippet MonthSelect()}
	<RangeCalendarMonthSelect
		{months}
		{monthFormat}
		value={month.month}
		onchange={(e) => {
			if (!placeholder) return;
			const v = Number.parseInt(e.currentTarget.value);
			const newPlaceholder = placeholder.set({ month: v });
			placeholder = newPlaceholder.subtract({ months: monthIndex });
		}}
	/>
{/snippet}

{#snippet YearSelect()}
	<RangeCalendarYearSelect {years} {yearFormat} value={month.year} />
{/snippet}

{#if captionLayout === "dropdown"}
	{@render MonthSelect()}
	{@render YearSelect()}
{:else if captionLayout === "dropdown-months"}
	{@render MonthSelect()}
	{#if placeholder}
		{formatYear(placeholder)}
	{/if}
{:else if captionLayout === "dropdown-years"}
	{#if placeholder}
		{formatMonth(placeholder)}
	{/if}
	{@render YearSelect()}
{:else}
	{formatMonth(month)} {formatYear(month)}
{/if}
