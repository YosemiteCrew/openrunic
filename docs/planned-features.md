# What is planned

What is described and not there yet, and which pillars of the product it is for. Each row leads to the issue that says
what its users get, or to the part of the [capability map](emr-capabilities.md) that says what is missing. When a feature
ships, its row moves to that map.

What needs a licence or a certificate and no engineering stands in the capability map, with its reason.
[feature-map.md](feature-map.md) is drawn from both pages by `cargo xtask roadmap`.

**Medicines** is a pillar to come: a workspace of its own, with its own sign-in, for the teams who develop, test, make
and supply medicines. It is built once its design is agreed. The areas from "The way in" on belong to it, and
[#675](https://github.com/YosemiteCrew/openrunic/issues/675) has the order in which they come and every issue in them.

## Clinical core

| Feature                                                             | State       | For                 | Described in                                                 |
| ------------------------------------------------------------------- | ----------- | ------------------- | ------------------------------------------------------------ |
| Care plans, goals and care teams written in the chart               | **Planned** | Hospitals, Patients | [#299](https://github.com/YosemiteCrew/openrunic/issues/299) |
| Referral cases that show what is missing and who does the next step | **Planned** | Hospitals           | [#471](https://github.com/YosemiteCrew/openrunic/issues/471) |
| Imaging studies shown in the chart                                  | **Planned** | Hospitals           | [capability map](emr-capabilities.md#platform)               |
| Incoming documents sorted on a screen                               | **Planned** | Hospitals           | [capability map](emr-capabilities.md#platform)               |

## Interoperability

| Feature                                                          | State       | For                   | Described in                                                 |
| ---------------------------------------------------------------- | ----------- | --------------------- | ------------------------------------------------------------ |
| Immunisation reports with everything the national guide asks for | **Planned** | Hospitals             | [#937](https://github.com/YosemiteCrew/openrunic/issues/937) |
| Preview of a C-CDA document before anything is imported          | **Planned** | Hospitals, Developers | [#477](https://github.com/YosemiteCrew/openrunic/issues/477) |

## Prescribing

| Feature                                               | State       | For                 | Described in                                                 |
| ----------------------------------------------------- | ----------- | ------------------- | ------------------------------------------------------------ |
| Directory of pharmacies to choose from                | **Planned** | Hospitals, Patients | [#325](https://github.com/YosemiteCrew/openrunic/issues/325) |
| Coverage and prior authorisation checked in the chart | **Planned** | Hospitals           | [#790](https://github.com/YosemiteCrew/openrunic/issues/790) |

## Revenue cycle

| Feature                                     | State       | For                 | Described in                                        |
| ------------------------------------------- | ----------- | ------------------- | --------------------------------------------------- |
| Eligibility asked of the payer              | **Planned** | Hospitals           | [capability map](emr-capabilities.md#revenue-cycle) |
| Agreed rates used when charges are captured | **Planned** | Hospitals           | [capability map](emr-capabilities.md#revenue-cycle) |
| Bills paid in the portal                    | **Planned** | Hospitals, Patients | [capability map](emr-capabilities.md#platform)      |

## Platform

| Feature                                              | State       | For                             | Described in                                                 |
| ---------------------------------------------------- | ----------- | ------------------------------- | ------------------------------------------------------------ |
| Appointments asked for and cancelled in the portal   | **Planned** | Hospitals, Patients             | [capability map](emr-capabilities.md#platform)               |
| Workspace for outside experts with records behind it | **Planned** | Patients                        | [#931](https://github.com/YosemiteCrew/openrunic/issues/931) |
| Stockroom screens                                    | **Planned** | Hospitals                       | [capability map](emr-capabilities.md#platform)               |
| Guided workflows for staff, patients and integrators | **Planned** | Hospitals, Patients, Developers | [#469](https://github.com/YosemiteCrew/openrunic/issues/469) |

## The way in

| Feature                                                | State       | For       | Described in                                                 |
| ------------------------------------------------------ | ----------- | --------- | ------------------------------------------------------------ |
| Landing page and request for access                    | **Planned** | Medicines | [#648](https://github.com/YosemiteCrew/openrunic/issues/648) |
| Sign-in of its own, also with the account of a company | **Planned** | Medicines | [#649](https://github.com/YosemiteCrew/openrunic/issues/649) |
| Organisations, members and roles                       | **Planned** | Medicines | [#650](https://github.com/YosemiteCrew/openrunic/issues/650) |
| One inbox for work and approvals                       | **Planned** | Medicines | [#651](https://github.com/YosemiteCrew/openrunic/issues/651) |

## Shared foundations

| Feature                                                     | State       | For       | Described in                                                 |
| ----------------------------------------------------------- | ----------- | --------- | ------------------------------------------------------------ |
| Master records, identifiers, units and dates                | **Planned** | Medicines | [#652](https://github.com/YosemiteCrew/openrunic/issues/652) |
| Access across organisations, with duties kept apart         | **Planned** | Medicines | [#653](https://github.com/YosemiteCrew/openrunic/issues/653) |
| Signatures and an audit trail that hold up at an inspection | **Planned** | Medicines | [#654](https://github.com/YosemiteCrew/openrunic/issues/654) |
| Deadlines, escalation and proof of every notice             | **Planned** | Medicines | [#655](https://github.com/YosemiteCrew/openrunic/issues/655) |
| Register of licences, named people and expiries             | **Planned** | Medicines | [#656](https://github.com/YosemiteCrew/openrunic/issues/656) |

## Studies

| Feature                                                                    | State       | For                            | Described in                                                 |
| -------------------------------------------------------------------------- | ----------- | ------------------------------ | ------------------------------------------------------------ |
| Studies designed from governed standards                                   | **Planned** | Medicines                      | [#657](https://github.com/YosemiteCrew/openrunic/issues/657) |
| Trial data, filled in from the clinical record where a site runs openrunic | **Planned** | Hospitals, Medicines           | [#658](https://github.com/YosemiteCrew/openrunic/issues/658) |
| Studies planned, run, monitored and closed                                 | **Planned** | Medicines                      | [#659](https://github.com/YosemiteCrew/openrunic/issues/659) |
| Trial master file, ready for an inspection                                 | **Planned** | Medicines                      | [#661](https://github.com/YosemiteCrew/openrunic/issues/661) |
| Participants found in the practice and invited by their own clinician      | **Planned** | Hospitals, Patients, Medicines | [#662](https://github.com/YosemiteCrew/openrunic/issues/662) |
| One app for participants: questionnaires, consent and visits               | **Planned** | Patients, Medicines            | [#858](https://github.com/YosemiteCrew/openrunic/issues/858) |
| Caregivers and representatives with a login of their own                   | **Planned** | Patients, Medicines            | [#771](https://github.com/YosemiteCrew/openrunic/issues/771) |
| Randomisation, study supplies and specimens                                | **Planned** | Medicines                      | [#664](https://github.com/YosemiteCrew/openrunic/issues/664) |
| Reproducible analyses, datasets and reports                                | **Planned** | Medicines                      | [#667](https://github.com/YosemiteCrew/openrunic/issues/667) |

## From molecule to pharmacy

| Feature                                        | State       | For       | Described in                                                 |
| ---------------------------------------------- | ----------- | --------- | ------------------------------------------------------------ |
| Medicine pipeline and non-clinical safety      | **Planned** | Medicines | [#670](https://github.com/YosemiteCrew/openrunic/issues/670) |
| Medicines made, released, shipped and recalled | **Planned** | Medicines | [#665](https://github.com/YosemiteCrew/openrunic/issues/665) |
| Registrations, submissions and labels          | **Planned** | Medicines | [#668](https://github.com/YosemiteCrew/openrunic/issues/668) |
| Adverse event reports and safety duties        | **Planned** | Medicines | [#666](https://github.com/YosemiteCrew/openrunic/issues/666) |
| Medical, commercial and real-world evidence    | **Planned** | Medicines | [#669](https://github.com/YosemiteCrew/openrunic/issues/669) |

## Across all areas

| Feature                                                | State       | For                            | Described in                                                 |
| ------------------------------------------------------ | ----------- | ------------------------------ | ------------------------------------------------------------ |
| Quality system and validation                          | **Planned** | Medicines                      | [#660](https://github.com/YosemiteCrew/openrunic/issues/660) |
| Research data shared lawfully by care providers        | **Planned** | Hospitals, Patients, Medicines | [#663](https://github.com/YosemiteCrew/openrunic/issues/663) |
| Assistant suggestions that a person accepts or rejects | **Planned** | Medicines                      | [#671](https://github.com/YosemiteCrew/openrunic/issues/671) |
| Records brought in from other systems, and a way out   | **Planned** | Medicines                      | [#672](https://github.com/YosemiteCrew/openrunic/issues/672) |
| One API with events, webhooks and recorded exports     | **Planned** | Developers, Medicines          | [#673](https://github.com/YosemiteCrew/openrunic/issues/673) |
| Typed client libraries and extension points            | **Planned** | Developers, Medicines          | [#780](https://github.com/YosemiteCrew/openrunic/issues/780) |
| Sandbox for the public API                             | **Planned** | Developers, Medicines          | [#839](https://github.com/YosemiteCrew/openrunic/issues/839) |
| One complete reference study as proof                  | **Planned** | Medicines                      | [#674](https://github.com/YosemiteCrew/openrunic/issues/674) |
