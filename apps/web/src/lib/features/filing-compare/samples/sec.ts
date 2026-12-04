/**
 * The SEC sample: parts of the annual report on Form 10-K of a company that
 * does not exist (Example Holdings, Inc., audited by Sample & Partners
 * LLP), for fiscal 2025 and fiscal 2026. Between them: a risk factor is
 * added and another reworded, net sales by segment change, a critical
 * audit matter is added, a new accounting standard is adopted, a note is
 * put in (`Note 11 — Restructuring`) so that `Note 11 — Contingencies`
 * becomes `Note 12 — Commitments and Contingencies`, and a lawsuit is added.
 */

const COVER = (year: number) => `ANNUAL REPORT ON FORM 10-K
Example Holdings, Inc.
For the fiscal year ended December 31, ${year}

PART I

Item 1. Business
Example Holdings, Inc. designs and manufactures industrial sensors, medical monitoring devices and energy storage systems. We sell our products through direct sales teams and distributors in more than 40 countries.
`;

const AUDITOR = `Item 8. Financial Statements and Supplementary Data

Report of Independent Registered Public Accounting Firm
To the Stockholders and the Board of Directors of Example Holdings, Inc.

Opinion on the Financial Statements
We have audited the accompanying consolidated balance sheets of Example Holdings, Inc. and subsidiaries and the related consolidated statements of operations, comprehensive income, stockholders' equity and cash flows. In our opinion, the financial statements present fairly, in all material respects, the financial position of the Company in conformity with accounting principles generally accepted in the United States of America.
`;

/** Fiscal 2025: the prior year. */
export const SEC_PRIOR = `${COVER(2025)}
Item 1A. Risk Factors
Our business is subject to many risks. You should carefully consider the risks described below.
Supply chain disruptions could increase our costs and delay shipments to customers.
We depend on a limited number of suppliers for semiconductor components.
Fluctuations in foreign currency exchange rates may adversely affect our results of operations.

PART II

Item 7. Management's Discussion and Analysis of Financial Condition and Results of Operations
Net sales increased 6% to $2,310.4 million in fiscal 2025, driven by higher volumes in Industrial Solutions.
(in millions)
Segment	FY 2025	FY 2024
Industrial Solutions	1,190.2	1,102.5
Medical Devices	640.8	611.0
Energy Systems	479.4	466.1
Total net sales	2,310.4	2,179.6
Operating margin	14.2%	13.8%

${AUDITOR}
Critical Audit Matters
The critical audit matters communicated below are matters arising from the current-period audit of the financial statements that were communicated or required to be communicated to the audit committee and that relate to accounts or disclosures that are material to the financial statements.

Revenue Recognition for Multiple-Element Arrangements — Refer to Note 2 to the financial statements
Critical Audit Matter Description
Certain contracts include equipment, installation and extended service. Allocating the transaction price to each performance obligation requires judgment about standalone selling prices.
How the Critical Audit Matter Was Addressed in the Audit
We tested the standalone selling prices used by management and recalculated the allocation for a sample of contracts.

Notes to Consolidated Financial Statements

Note 1 — Summary of Significant Accounting Policies
The consolidated financial statements include the accounts of Example Holdings, Inc. and its wholly owned subsidiaries. Property, plant and equipment are depreciated over estimated useful lives of 5 to 12 years.

Note 10 — Debt
The Company has a $500.0 million revolving credit facility maturing in 2029. As of December 31, 2025, $120.0 million was outstanding under the facility.

Note 11 — Contingencies
The Company is subject to various legal proceedings and claims arising in the ordinary course of business. Management does not believe that the outcome of these matters will have a material adverse effect on the Company's financial position.

Note 12 — Subsequent Events
The Company evaluated subsequent events through the date the financial statements were issued and identified none requiring disclosure.
`;

/** Fiscal 2026: the current year. */
export const SEC_CURRENT = `${COVER(2026)}
Item 1A. Risk Factors
Our business is subject to many risks. You should carefully consider the risks described below.
Supply chain disruptions, including export restrictions on advanced components, could increase our costs and delay shipments to customers.
We depend on a limited number of suppliers for semiconductor components.
A cybersecurity incident could disrupt our operations, compromise customer data and expose us to litigation.
Fluctuations in foreign currency exchange rates may adversely affect our results of operations.

PART II

Item 7. Management's Discussion and Analysis of Financial Condition and Results of Operations
Net sales increased 4% to $2,402.9 million in fiscal 2026, as growth in Medical Devices offset lower volumes in Energy Systems.
(in millions)
Segment	FY 2026	FY 2025
Industrial Solutions	1,231.5	1,190.2
Medical Devices	742.6	640.8
Energy Systems	428.8	479.4
Total net sales	2,402.9	2,310.4
Operating margin	12.9%	14.2%

${AUDITOR}
Critical Audit Matters
The critical audit matters communicated below are matters arising from the current-period audit of the financial statements that were communicated or required to be communicated to the audit committee and that relate to accounts or disclosures that are material to the financial statements.

Revenue Recognition for Multiple-Element Arrangements — Refer to Note 2 to the financial statements
Critical Audit Matter Description
Certain contracts include equipment, installation, extended service and software subscriptions. Allocating the transaction price to each performance obligation requires significant judgment about standalone selling prices.
How the Critical Audit Matter Was Addressed in the Audit
We tested the standalone selling prices used by management and recalculated the allocation for a sample of contracts.

Goodwill Impairment Assessment for the Energy Systems Reporting Unit — Refer to Note 7 to the financial statements
Critical Audit Matter Description
The fair value of the Energy Systems reporting unit exceeded its carrying value by 6%. Management's estimate depends on forecasts of revenue growth and the discount rate.
How the Critical Audit Matter Was Addressed in the Audit
With the assistance of valuation specialists, we evaluated the discount rate and compared the forecasts with historical results and industry data.

Notes to Consolidated Financial Statements

Note 1 — Summary of Significant Accounting Policies
The consolidated financial statements include the accounts of Example Holdings, Inc. and its wholly owned subsidiaries. Property, plant and equipment are depreciated over estimated useful lives of 5 to 12 years.
Recently adopted accounting pronouncements: in fiscal 2026 the Company adopted ASU 2023-09, Improvements to Income Tax Disclosures, on a retrospective basis.

Note 10 — Debt
The Company has a $500.0 million revolving credit facility maturing in 2029. As of December 31, 2026, $185.0 million was outstanding under the facility.

Note 11 — Restructuring
In the third quarter of fiscal 2026 the Company approved a plan to consolidate two Energy Systems plants and recorded restructuring charges of $18.6 million, primarily severance.

Note 12 — Commitments and Contingencies
The Company is subject to various legal proceedings and claims arising in the ordinary course of business. In March 2026 a customer filed a lawsuit alleging breach of warranty and seeking damages of $42.0 million; the Company believes the claim is without merit. The Company has purchase commitments of $96.3 million for components through 2028.

Note 13 — Subsequent Events
The Company evaluated subsequent events through the date the financial statements were issued and identified none requiring disclosure.
`;
