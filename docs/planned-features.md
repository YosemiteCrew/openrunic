# What is planned

What is described and not there yet, and which pillars of the product it is for. Each row leads to the issue that says
what its users get, or to the page that says what is missing, which is mostly the
[capability map](emr-capabilities.md). Where a feature has parts, they are listed below the table of its area, each with an
issue of its own. When a feature ships, its row moves to that map.

What needs a licence or a certificate and no engineering stands in the capability map, with its reason.
[feature-map.md](feature-map.md) is drawn from both pages by `cargo xtask roadmap`.

**Pharma** is a pillar to come: a workspace of its own, with its own sign-in, for the teams who develop, test, make and
supply medicines. It is built once its design is agreed. The areas from "The way in" on belong to it, and
[#675](https://github.com/YosemiteCrew/openrunic/issues/675) has the order in which they come.

## Clinical core

| Feature                                                             | State       | For                 | Described in                                                 |
| ------------------------------------------------------------------- | ----------- | ------------------- | ------------------------------------------------------------ |
| Care plans, goals and care teams written in the chart               | **Planned** | Hospitals, Patients | [#299](https://github.com/YosemiteCrew/openrunic/issues/299) |
| Referral cases that show what is missing and who does the next step | **Planned** | Hospitals           | [#471](https://github.com/YosemiteCrew/openrunic/issues/471) |
| Imaging studies shown in the chart                                  | **Planned** | Hospitals           | [capability map](emr-capabilities.md#platform)               |
| Documents added to a chart, and those that came in sorted           | **Planned** | Hospitals           | [capability map](emr-capabilities.md#platform)               |
| Appointments moved and cancelled in the diary                       | **Planned** | Hospitals           | [capability map](emr-capabilities.md#clinical-core)          |
| Specimens tracked on a page                                         | **Planned** | Hospitals           | [capability map](emr-capabilities.md#clinical-core)          |
| Visits and their notes begun on a page                              | **Planned** | Hospitals           | [capability map](emr-capabilities.md#clinical-core)          |
| Details of a registered patient corrected on a page                 | **Planned** | Hospitals           | [capability map](emr-capabilities.md#clinical-core)          |
| Times shown in the time zone of the site                            | **Planned** | Hospitals, Patients | [capability map](emr-capabilities.md#clinical-core)          |

## Interoperability

| Feature                                                           | State       | For                   | Described in                                                 |
| ----------------------------------------------------------------- | ----------- | --------------------- | ------------------------------------------------------------ |
| Immunisation reports with everything the national guide asks for  | **Planned** | Hospitals             | [#937](https://github.com/YosemiteCrew/openrunic/issues/937) |
| Preview of a C-CDA document before anything is imported           | **Planned** | Hospitals, Developers | [#477](https://github.com/YosemiteCrew/openrunic/issues/477) |
| Orders, claims and results exchanged with laboratories and payers | **Planned** | Hospitals, Developers | [capability map](emr-capabilities.md#interoperability)       |
| Programs that sign in without a person (SMART Backend Services)   | **Planned** | Developers            | [capability map](emr-capabilities.md#interoperability)       |

## Prescribing

| Feature                                                 | State       | For                 | Described in                                                 |
| ------------------------------------------------------- | ----------- | ------------------- | ------------------------------------------------------------ |
| Directory of pharmacies to choose from                  | **Planned** | Hospitals, Patients | [#325](https://github.com/YosemiteCrew/openrunic/issues/325) |
| Coverage and prior authorisation checked in the chart   | **Planned** | Hospitals           | [#790](https://github.com/YosemiteCrew/openrunic/issues/790) |
| Prescriptions written, signed and cancelled on a page   | **Planned** | Hospitals           | [capability map](emr-capabilities.md#prescribing)            |
| Screening that a prescription needs before it is signed | **Planned** | Hospitals           | [capability map](emr-capabilities.md#prescribing)            |

## Revenue cycle

| Feature                                               | State       | For                 | Described in                                        |
| ----------------------------------------------------- | ----------- | ------------------- | --------------------------------------------------- |
| Eligibility asked of the payer                        | **Planned** | Hospitals           | [capability map](emr-capabilities.md#revenue-cycle) |
| Agreed rates and discounts by income used for charges | **Planned** | Hospitals           | [capability map](emr-capabilities.md#revenue-cycle) |
| Bills paid in the portal                              | **Planned** | Hospitals, Patients | [capability map](emr-capabilities.md#platform)      |
| Statements made on a page                             | **Planned** | Hospitals           | [capability map](emr-capabilities.md#revenue-cycle) |
| Insurance policies and insurers recorded on a page    | **Planned** | Hospitals           | [capability map](emr-capabilities.md#revenue-cycle) |

## Quality and compliance

| Feature                                          | State       | For       | Described in                                                 |
| ------------------------------------------------ | ----------- | --------- | ------------------------------------------------------------ |
| Emergency access to a chart asked for on a page  | **Planned** | Hospitals | [capability map](emr-capabilities.md#quality-and-compliance) |
| Quality measures and MIPS scores shown on a page | **Planned** | Hospitals | [capability map](emr-capabilities.md#quality-and-compliance) |

## Platform

| Feature                                                     | State       | For                             | Described in                                                 |
| ----------------------------------------------------------- | ----------- | ------------------------------- | ------------------------------------------------------------ |
| Appointments asked for and cancelled in the portal          | **Planned** | Hospitals, Patients             | [capability map](emr-capabilities.md#platform)               |
| Workspace for outside experts with records behind it        | **Planned** | Patients                        | [#931](https://github.com/YosemiteCrew/openrunic/issues/931) |
| Stockroom screens                                           | **Planned** | Hospitals                       | [capability map](emr-capabilities.md#platform)               |
| Guided workflows for staff, patients and integrators        | **Planned** | Hospitals, Patients, Developers | [#469](https://github.com/YosemiteCrew/openrunic/issues/469) |
| First practice set up with one command                      | **Planned** | Hospitals                       | [guide](self-hosting.md#begin-with-a-practice-of-your-own)   |
| Accounts of colleagues changed on a page                    | **Planned** | Hospitals                       | [capability map](emr-capabilities.md#platform)               |
| Conversations with a patient begun on a page                | **Planned** | Hospitals, Patients             | [capability map](emr-capabilities.md#platform)               |
| Laboratory reports and signed notes in the portal           | **Planned** | Patients                        | [capability map](emr-capabilities.md#platform)               |
| Forms filled in by staff on a page                          | **Planned** | Hospitals                       | [capability map](emr-capabilities.md#platform)               |
| Answers of a form used in searches, reports and graphs      | **Planned** | Hospitals                       | [capability map](emr-capabilities.md#platform)               |
| What the assistant has prepared confirmed with a button     | **Planned** | Hospitals                       | [capability map](emr-capabilities.md#platform)               |
| More that the assistant looks up and prepares for the staff | **Planned** | Hospitals                       | [#932](https://github.com/YosemiteCrew/openrunic/issues/932) |
| Dictation through a hosted service, tried with a real one   | **Planned** | Hospitals, Patients             | [#585](https://github.com/YosemiteCrew/openrunic/issues/585) |
| Patient list and registration in Spanish                    | **Planned** | Hospitals                       | [capability map](emr-capabilities.md#platform)               |
| Patient portal as an image, started with all the rest       | **Planned** | Hospitals, Patients             | [runbook](ops-runbook.md#known-gaps)                         |
| Files behind documents in the backup                        | **Planned** | Hospitals                       | [runbook](ops-runbook.md#the-files-behind-documents)         |

## The way in

| Feature                                                | State       | For    | Described in                                                 |
| ------------------------------------------------------ | ----------- | ------ | ------------------------------------------------------------ |
| Landing page and request for access                    | **Planned** | Pharma | [#648](https://github.com/YosemiteCrew/openrunic/issues/648) |
| Sign-in of its own, also with the account of a company | **Planned** | Pharma | [#649](https://github.com/YosemiteCrew/openrunic/issues/649) |
| Organisations, members and roles                       | **Planned** | Pharma | [#650](https://github.com/YosemiteCrew/openrunic/issues/650) |
| One inbox for work and approvals                       | **Planned** | Pharma | [#651](https://github.com/YosemiteCrew/openrunic/issues/651) |

### Landing page and request for access

- [#646](https://github.com/YosemiteCrew/openrunic/issues/646) Design the landing page and sign-in for sponsor, site and regulatory users

### Sign-in of its own, also with the account of a company

- [#807](https://github.com/YosemiteCrew/openrunic/issues/807) Organisation administrators connect company sign-in for their staff

### One inbox for work and approvals

- [#647](https://github.com/YosemiteCrew/openrunic/issues/647) Design the shell and approvals inbox for sponsor, site and regulatory staff
- [#708](https://github.com/YosemiteCrew/openrunic/issues/708) Approvers and QA heads review, approve and sign from a phone or tablet
  - [#911](https://github.com/YosemiteCrew/openrunic/issues/911) Approvers and QA heads sign tasks and scan documents from their phone

## Shared foundations

| Feature                                                     | State       | For    | Described in                                                 |
| ----------------------------------------------------------- | ----------- | ------ | ------------------------------------------------------------ |
| Master records, identifiers, units and dates                | **Planned** | Pharma | [#652](https://github.com/YosemiteCrew/openrunic/issues/652) |
| Access across organisations, with duties kept apart         | **Planned** | Pharma | [#653](https://github.com/YosemiteCrew/openrunic/issues/653) |
| Signatures and an audit trail that hold up at an inspection | **Planned** | Pharma | [#654](https://github.com/YosemiteCrew/openrunic/issues/654) |
| Deadlines, escalation and proof of every notice             | **Planned** | Pharma | [#655](https://github.com/YosemiteCrew/openrunic/issues/655) |
| Register of licences, named people and expiries             | **Planned** | Pharma | [#656](https://github.com/YosemiteCrew/openrunic/issues/656) |

### Master records, identifiers, units and dates

- [#895](https://github.com/YosemiteCrew/openrunic/issues/895) Data governance leads define new master data domains and release them

### Access across organisations, with duties kept apart

- [#706](https://github.com/YosemiteCrew/openrunic/issues/706) System administrators grant access by role profile and onboard partners

### Signatures and an audit trail that hold up at an inspection

- [#707](https://github.com/YosemiteCrew/openrunic/issues/707) Approvers and QA heads route reviews, sign in batches and delegate tasks
- [#760](https://github.com/YosemiteCrew/openrunic/issues/760) Legal counsel track each matter with its holds, productions and exposure
  - [#841](https://github.com/YosemiteCrew/openrunic/issues/841) Legal counsel see each matter with its claims, links, reserves and deadlines

### Deadlines, escalation and proof of every notice

- [#743](https://github.com/YosemiteCrew/openrunic/issues/743) System administrators edit routine notices and users choose how they get them

## Studies

| Feature                                                                    | State       | For                         | Described in                                                 |
| -------------------------------------------------------------------------- | ----------- | --------------------------- | ------------------------------------------------------------ |
| Studies designed from governed standards                                   | **Planned** | Pharma                      | [#657](https://github.com/YosemiteCrew/openrunic/issues/657) |
| Trial data, filled in from the clinical record where a site runs openrunic | **Planned** | Hospitals, Pharma           | [#658](https://github.com/YosemiteCrew/openrunic/issues/658) |
| Results of a study reviewed by the investigators at the site               | **Planned** | Hospitals, Pharma           | [#722](https://github.com/YosemiteCrew/openrunic/issues/722) |
| Studies planned, run, monitored and closed                                 | **Planned** | Pharma                      | [#659](https://github.com/YosemiteCrew/openrunic/issues/659) |
| One profile of a site for every study it is asked to join                  | **Planned** | Hospitals, Pharma           | [#827](https://github.com/YosemiteCrew/openrunic/issues/827) |
| Ethics committee reviews, from the submission to the letter                | **Planned** | Hospitals, Pharma           | [#761](https://github.com/YosemiteCrew/openrunic/issues/761) |
| Trial master file, ready for an inspection                                 | **Planned** | Pharma                      | [#661](https://github.com/YosemiteCrew/openrunic/issues/661) |
| Participants found in the practice and invited by their own clinician      | **Planned** | Hospitals, Patients, Pharma | [#662](https://github.com/YosemiteCrew/openrunic/issues/662) |
| Studies that people find for themselves                                    | **Planned** | Patients, Pharma            | [#830](https://github.com/YosemiteCrew/openrunic/issues/830) |
| One app for participants: questionnaires, consent and visits               | **Planned** | Patients, Pharma            | [#858](https://github.com/YosemiteCrew/openrunic/issues/858) |
| Questionnaires that say when they are due, late or closed                  | **Planned** | Patients, Pharma            | [#818](https://github.com/YosemiteCrew/openrunic/issues/818) |
| Study card that a participant can show to any doctor                       | **Planned** | Patients, Pharma            | [#738](https://github.com/YosemiteCrew/openrunic/issues/738) |
| Caregivers and representatives with a login of their own                   | **Planned** | Patients, Pharma            | [#771](https://github.com/YosemiteCrew/openrunic/issues/771) |
| Randomisation, study supplies and specimens                                | **Planned** | Pharma                      | [#664](https://github.com/YosemiteCrew/openrunic/issues/664) |
| Reproducible analyses, datasets and reports                                | **Planned** | Pharma                      | [#667](https://github.com/YosemiteCrew/openrunic/issues/667) |

### Studies designed from governed standards

- [#762](https://github.com/YosemiteCrew/openrunic/issues/762) Study designers and patient organisations review protocol burden together
- [#857](https://github.com/YosemiteCrew/openrunic/issues/857) Medical coders use standardised queries and custom term groups
- [#874](https://github.com/YosemiteCrew/openrunic/issues/874) Medical writers edit protocol sections in their own word processor
- [#875](https://github.com/YosemiteCrew/openrunic/issues/875) Standards librarians query by version state and approve drafts in bulk

### Trial data, filled in from the clinical record where a site runs openrunic

- [#719](https://github.com/YosemiteCrew/openrunic/issues/719) Data managers and study builders write, test and preview checks and forms
- [#720](https://github.com/YosemiteCrew/openrunic/issues/720) Medical coders code study terms in one workbench across studies
  - [#767](https://github.com/YosemiteCrew/openrunic/issues/767) Medical coders request a new dictionary term and code provisionally
  - [#775](https://github.com/YosemiteCrew/openrunic/issues/775) Medical coders pick from ranked dictionary terms for unmatched verbatims
  - [#826](https://github.com/YosemiteCrew/openrunic/issues/826) Coding managers sample coded terms for second review and track error rates
- [#721](https://github.com/YosemiteCrew/openrunic/issues/721) Data managers plan review, route queries and lock clean participants
  - [#817](https://github.com/YosemiteCrew/openrunic/issues/817) Data managers and coders see stale codes and failed checks block lock
- [#723](https://github.com/YosemiteCrew/openrunic/issues/723) Data managers combine outside data, enter paper forms and deliver data
- [#739](https://github.com/YosemiteCrew/openrunic/issues/739) Site coordinators upload trial images that central readers view in the browser
- [#782](https://github.com/YosemiteCrew/openrunic/issues/782) Site coordinators link repeated records and monitors verify uploaded source
- [#795](https://github.com/YosemiteCrew/openrunic/issues/795) Medical coders and programmers work to governed rules and raise data issues
- [#813](https://github.com/YosemiteCrew/openrunic/issues/813) Data managers apply site-signed self-evident corrections
- [#843](https://github.com/YosemiteCrew/openrunic/issues/843) Data managers turn a protocol into a tested study build and listings
  - [#898](https://github.com/YosemiteCrew/openrunic/issues/898) Study builders get a cited draft study definition from a protocol
- [#850](https://github.com/YosemiteCrew/openrunic/issues/850) Site coordinators enter past visits and train on the site's protocol version
- [#856](https://github.com/YosemiteCrew/openrunic/issues/856) Lead data managers see team workload, assign work and share listings
- [#873](https://github.com/YosemiteCrew/openrunic/issues/873) Data managers draw forms for ad hoc studies that stay traceable
- [#877](https://github.com/YosemiteCrew/openrunic/issues/877) Data managers and statisticians keep raw wearable signal as study data

### Studies planned, run, monitored and closed

- [#728](https://github.com/YosemiteCrew/openrunic/issues/728) Study managers take each site from first contact to green light on plan
  - [#815](https://github.com/YosemiteCrew/openrunic/issues/815) Budget specialists generate site budgets from the visit schedule
  - [#851](https://github.com/YosemiteCrew/openrunic/issues/851) Study managers and investigators agree each site's operational plan
- [#729](https://github.com/YosemiteCrew/openrunic/issues/729) Study managers source research providers and exchange study status with them
- [#730](https://github.com/YosemiteCrew/openrunic/issues/730) Clinical finance staff split, batch and adjust site payments with remittance
  - [#744](https://github.com/YosemiteCrew/openrunic/issues/744) Clinical finance staff clear payee holds, track receivables and PO balances
  - [#819](https://github.com/YosemiteCrew/openrunic/issues/819) Clinical finance staff pay site advances and recover them from earnings
  - [#899](https://github.com/YosemiteCrew/openrunic/issues/899) Clinical payment specialists pay sites by arm, cohort and amendment
- [#731](https://github.com/YosemiteCrew/openrunic/issues/731) Monitors send visit confirmation and follow-up letters from the visit
- [#740](https://github.com/YosemiteCrew/openrunic/issues/740) Study managers forecast cost to complete and turn meetings into tracked actions
- [#745](https://github.com/YosemiteCrew/openrunic/issues/745) Study managers track team actions, effort burn and lessons learned
- [#746](https://github.com/YosemiteCrew/openrunic/issues/746) Medical monitors answer site protocol questions the same way everywhere
- [#776](https://github.com/YosemiteCrew/openrunic/issues/776) Clinical operations leads compare study start-up and enrolment to past studies
- [#791](https://github.com/YosemiteCrew/openrunic/issues/791) Study managers and lead monitors prioritise studies and review visit reports
- [#792](https://github.com/YosemiteCrew/openrunic/issues/792) Clinical finance closes period accruals and re-rates amended budgets
- [#859](https://github.com/YosemiteCrew/openrunic/issues/859) Monitors get one workspace and study managers find sites from a directory
- [#860](https://github.com/YosemiteCrew/openrunic/issues/860) EU ethics committee administrators track their legal deadlines per application
- [#900](https://github.com/YosemiteCrew/openrunic/issues/900) Clinical operations leads sync site contacts with a relationship system

### Ethics committee reviews, from the submission to the letter

- [#806](https://github.com/YosemiteCrew/openrunic/issues/806) Ethics committee administrators keep registration, meetings and monitoring
  - [#834](https://github.com/YosemiteCrew/openrunic/issues/834) Ethics committee administrators run live meetings and approve minutes
- [#811](https://github.com/YosemiteCrew/openrunic/issues/811) Ethics committee administrators clear conflicts, ancillary reviews and fees
- [#825](https://github.com/YosemiteCrew/openrunic/issues/825) Institutional officials oversee the review programme and assurances
- [#872](https://github.com/YosemiteCrew/openrunic/issues/872) Ethics committee staff take in submissions and safety reports and search them

### Trial master file, ready for an inspection

- [#768](https://github.com/YosemiteCrew/openrunic/issues/768) TMF specialists refile records and correct metadata with a reason
- [#793](https://github.com/YosemiteCrew/openrunic/issues/793) TMF managers and archivists reconcile, review and archive the study file
- [#828](https://github.com/YosemiteCrew/openrunic/issues/828) TMF managers see file health across studies and chase missing documents
- [#863](https://github.com/YosemiteCrew/openrunic/issues/863) Archivists migrate archived trial files to new formats with proof

### Participants found in the practice and invited by their own clinician

- [#684](https://github.com/YosemiteCrew/openrunic/issues/684) Investigators and coordinators run consent exceptions and children's studies
  - [#876](https://github.com/YosemiteCrew/openrunic/issues/876) Study coordinators and IRBs handle ward advocates and military consent waivers

### Randomisation, study supplies and specimens

- [#737](https://github.com/YosemiteCrew/openrunic/issues/737) Research pharmacists record dose preparation and sites stop at enrolment caps
- [#769](https://github.com/YosemiteCrew/openrunic/issues/769) Medical monitors confirm eligibility before a participant is randomised
- [#770](https://github.com/YosemiteCrew/openrunic/issues/770) Supply planners share one product inventory across several studies
- [#794](https://github.com/YosemiteCrew/openrunic/issues/794) Supply managers handle arm closure, first shipments and stock transfers
- [#808](https://github.com/YosemiteCrew/openrunic/issues/808) Clinical supply managers count stock, watch supply and ship safely
- [#820](https://github.com/YosemiteCrew/openrunic/issues/820) Sites replace a participant's lost or damaged supply and keep counts right
- [#829](https://github.com/YosemiteCrew/openrunic/issues/829) Randomisation managers roll participants into extension studies
- [#849](https://github.com/YosemiteCrew/openrunic/issues/849) Randomisation managers open dose levels only after committee decisions
  - [#862](https://github.com/YosemiteCrew/openrunic/issues/862) Randomisation managers hold cohorts for sentinel dosing and staggering
- [#861](https://github.com/YosemiteCrew/openrunic/issues/861) Supply managers forecast, ship and reconcile ancillary study supplies
- [#878](https://github.com/YosemiteCrew/openrunic/issues/878) Unblinded statisticians run response-adaptive randomisation safely
- [#879](https://github.com/YosemiteCrew/openrunic/issues/879) Lab analysts run assay plates and calculate results in the workspace
- [#880](https://github.com/YosemiteCrew/openrunic/issues/880) Sample managers track import samples and move held samples on closedown
- [#901](https://github.com/YosemiteCrew/openrunic/issues/901) Clinical supply managers track supply cost and scan stock on handhelds

### Reproducible analyses, datasets and reports

- [#688](https://github.com/YosemiteCrew/openrunic/issues/688) Statistical programmers use the licensed statistical language and R as equals
- [#747](https://github.com/YosemiteCrew/openrunic/issues/747) Pharmacokineticists run PK analyses and compare model diagnostics
- [#748](https://github.com/YosemiteCrew/openrunic/issues/748) Programming leads track every dataset and output per data cut
  - [#814](https://github.com/YosemiteCrew/openrunic/issues/814) Lead statisticians triage ad hoc analysis requests after lock
- [#749](https://github.com/YosemiteCrew/openrunic/issues/749) Study directors generate SEND datasets from data captured in the product
- [#783](https://github.com/YosemiteCrew/openrunic/issues/783) Statistical programmers edit, run and promote code in one governed session
- [#881](https://github.com/YosemiteCrew/openrunic/issues/881) Data managers and statisticians explore study data in tiered dashboards
- [#902](https://github.com/YosemiteCrew/openrunic/issues/902) Lead statisticians pool studies and balance programmers across studies

## From molecule to patient

| Feature                                           | State       | For               | Described in                                                 |
| ------------------------------------------------- | ----------- | ----------------- | ------------------------------------------------------------ |
| Medicine pipeline and non-clinical safety         | **Planned** | Pharma            | [#670](https://github.com/YosemiteCrew/openrunic/issues/670) |
| Medicines made, released, shipped and recalled    | **Planned** | Pharma            | [#665](https://github.com/YosemiteCrew/openrunic/issues/665) |
| Registrations, submissions and labels             | **Planned** | Pharma            | [#668](https://github.com/YosemiteCrew/openrunic/issues/668) |
| Adverse event reports and safety duties           | **Planned** | Pharma            | [#666](https://github.com/YosemiteCrew/openrunic/issues/666) |
| Medical, commercial and real-world evidence       | **Planned** | Pharma            | [#669](https://github.com/YosemiteCrew/openrunic/issues/669) |
| Approved medical content that doctors can look up | **Planned** | Hospitals, Pharma | [#846](https://github.com/YosemiteCrew/openrunic/issues/846) |
| Support for patients on the way to their therapy  | **Planned** | Patients, Pharma  | [#789](https://github.com/YosemiteCrew/openrunic/issues/789) |

### Medicine pipeline and non-clinical safety

- [#678](https://github.com/YosemiteCrew/openrunic/issues/678) Regulatory affairs managers run US and EU orphan designations end to end
- [#679](https://github.com/YosemiteCrew/openrunic/issues/679) Patent counsel and regulatory teams file patent listings and term extensions
  - [#750](https://github.com/YosemiteCrew/openrunic/issues/750) Patent attorneys capture inventions, clear rights and never miss a deadline
- [#741](https://github.com/YosemiteCrew/openrunic/issues/741) Portfolio leads compare assets and pick a funded scenario against a budget
- [#764](https://github.com/YosemiteCrew/openrunic/issues/764) Toxicology study directors and test facility staff track each test animal in GLP safety studies
  - [#805](https://github.com/YosemiteCrew/openrunic/issues/805) In vivo scientists record doses and observations for test animals in GLP toxicology studies
- [#765](https://github.com/YosemiteCrew/openrunic/issues/765) Study pathologists record necropsy, histopathology and peer review
  - [#842](https://github.com/YosemiteCrew/openrunic/issues/842) Study pathologists read, annotate and peer review whole slide images
- [#766](https://github.com/YosemiteCrew/openrunic/issues/766) Animal welfare officers run the ethics committee's reviews and returns
- [#816](https://github.com/YosemiteCrew/openrunic/issues/816) Sponsor toxicologists oversee studies placed at contract labs
- [#824](https://github.com/YosemiteCrew/openrunic/issues/824) GLP archivists hold study archives, loans and retention dates

### Medicines made, released, shipped and recalled

- [#681](https://github.com/YosemiteCrew/openrunic/issues/681) Regulatory affairs managers decide, send and defend US shortage notices
- [#683](https://github.com/YosemiteCrew/openrunic/issues/683) Production and quality managers run US licence checks and reports for human biological medicines
- [#732](https://github.com/YosemiteCrew/openrunic/issues/732) QC analysts and reviewers run guided tests, stability pulls and imports
  - [#752](https://github.com/YosemiteCrew/openrunic/issues/752) QC analysts and microbiologists run the lab queue, micro and monitoring
  - [#833](https://github.com/YosemiteCrew/openrunic/issues/833) Stability coordinators assess chamber excursions and generate stability reports
  - [#853](https://github.com/YosemiteCrew/openrunic/issues/853) QC analysts run staged tests that decide conformance only at the end
- [#733](https://github.com/YosemiteCrew/openrunic/issues/733) Qualified persons and supply planners see release queue, plan and stock
  - [#754](https://github.com/YosemiteCrew/openrunic/issues/754) Supply planners set stock targets, approve forecasts and track accuracy
- [#753](https://github.com/YosemiteCrew/openrunic/issues/753) Production managers and operators see the floor, hand over and log downtime
- [#755](https://github.com/YosemiteCrew/openrunic/issues/755) Process development scientists record studies and derive proven ranges
- [#787](https://github.com/YosemiteCrew/openrunic/issues/787) Distribution QA managers judge excursions against what budget remains
- [#801](https://github.com/YosemiteCrew/openrunic/issues/801) Packaging engineers keep packaging leachables and integrity evidence
  - [#835](https://github.com/YosemiteCrew/openrunic/issues/835) Packaging engineers prove each pack and shipper survives transport testing
- [#868](https://github.com/YosemiteCrew/openrunic/issues/868) Warehouse operators receive, verify, count and pick by scanning on a handheld
- [#906](https://github.com/YosemiteCrew/openrunic/issues/906) Logistics planners book carriers, track freight and issue export invoices

### Registrations, submissions and labels

- [#677](https://github.com/YosemiteCrew/openrunic/issues/677) Regulatory affairs managers run US paediatric plans, deferrals and waivers
- [#680](https://github.com/YosemiteCrew/openrunic/issues/680) Regulatory affairs managers track confirmatory studies and withdrawal steps
- [#687](https://github.com/YosemiteCrew/openrunic/issues/687) Regulatory affairs managers run EU duties under the old and new medicines law
- [#715](https://github.com/YosemiteCrew/openrunic/issues/715) Regulatory managers file agency letters, reuse answers, track commitments
- [#716](https://github.com/YosemiteCrew/openrunic/issues/716) Regulatory leads assess rule changes and hand country tasks to local teams
- [#717](https://github.com/YosemiteCrew/openrunic/issues/717) Medical writers author, review and QC submission documents together
- [#718](https://github.com/YosemiteCrew/openrunic/issues/718) Publishers import past dossiers, fix PDFs and publish for more regions
  - [#848](https://github.com/YosemiteCrew/openrunic/issues/848) Regulatory operations leads plan reports and publish documents as they finish
  - [#904](https://github.com/YosemiteCrew/openrunic/issues/904) Regulatory operations admins give partners standing archive access
- [#736](https://github.com/YosemiteCrew/openrunic/issues/736) Translation coordinators exchange files with translators and check every version
- [#751](https://github.com/YosemiteCrew/openrunic/issues/751) Regulatory strategists keep a versioned strategy backed by precedents
- [#777](https://github.com/YosemiteCrew/openrunic/issues/777) Regulatory affairs managers see a product's registrations on a world map
- [#785](https://github.com/YosemiteCrew/openrunic/issues/785) Regulatory affairs managers load country rules and check pack eligibility
- [#799](https://github.com/YosemiteCrew/openrunic/issues/799) Product data stewards see portfolio data gaps and fix them in bulk
- [#832](https://github.com/YosemiteCrew/openrunic/issues/832) Regulatory teams get cited drafts, triage proposals and scoped contractors
- [#852](https://github.com/YosemiteCrew/openrunic/issues/852) Regulatory reviewers pick the right legal route for each label change
- [#867](https://github.com/YosemiteCrew/openrunic/issues/867) Regulatory affairs managers load existing registrations in reviewed batches
- [#883](https://github.com/YosemiteCrew/openrunic/issues/883) Labelling leads produce homeopathic labels from the closed EU list
- [#888](https://github.com/YosemiteCrew/openrunic/issues/888) Device regulatory specialists document custom made devices per patient

### Adverse event reports and safety duties

- [#682](https://github.com/YosemiteCrew/openrunic/issues/682) Case processors and regulatory managers send US device reports and recalls
- [#700](https://github.com/YosemiteCrew/openrunic/issues/700) Case processors take in bulk and form reports and review cases faster
  - [#772](https://github.com/YosemiteCrew/openrunic/issues/772) Any employee reports an adverse event from a phone, even offline
  - [#821](https://github.com/YosemiteCrew/openrunic/issues/821) Employees report an adverse event they heard of from their phone, offline
- [#701](https://github.com/YosemiteCrew/openrunic/issues/701) Safety managers see case workload, limit access and export case sets
  - [#773](https://github.com/YosemiteCrew/openrunic/issues/773) The qualified person for pharmacovigilance sees the whole system on one page
    - [#831](https://github.com/YosemiteCrew/openrunic/issues/831) QPPVs see every safety system measure with dated oversight snapshots
- [#702](https://github.com/YosemiteCrew/openrunic/issues/702) Signal analysts and safety boards review alerts, cases and decisions
- [#703](https://github.com/YosemiteCrew/openrunic/issues/703) Regulatory reporters meet Japan, China, Korea and US supplement rules
- [#704](https://github.com/YosemiteCrew/openrunic/issues/704) Trial safety physicians unblind cases at study end and review programmes
- [#705](https://github.com/YosemiteCrew/openrunic/issues/705) Safety agreement managers generate agreements and track partner deliverables
- [#784](https://github.com/YosemiteCrew/openrunic/issues/784) Safety managers classify support programmes and document data collection
- [#796](https://github.com/YosemiteCrew/openrunic/issues/796) Safety case reviewers see what changed and rule changes are tested first
- [#864](https://github.com/YosemiteCrew/openrunic/issues/864) Case processors and signal physicians screen literature and cross report cases
- [#882](https://github.com/YosemiteCrew/openrunic/issues/882) Case processors complete drug data and safety writers reuse report sections
- [#903](https://github.com/YosemiteCrew/openrunic/issues/903) Case processors tidy narratives and partners co-edit safety drafts

### Medical, commercial and real-world evidence

- [#676](https://github.com/YosemiteCrew/openrunic/issues/676) Market access managers run TRICARE refunds and US government price duties
  - [#758](https://github.com/YosemiteCrew/openrunic/issues/758) Pricing and trade managers screen price changes and run distributor fees
  - [#803](https://github.com/YosemiteCrew/openrunic/issues/803) Pricing and trade managers accrue national rebates and watch parallel trade
- [#689](https://github.com/YosemiteCrew/openrunic/issues/689) Promotional reviewers and brand teams take a piece from brief to channel
  - [#756](https://github.com/YosemiteCrew/openrunic/issues/756) Promotional reviewers close comments, check final proofs and see review flow
    - [#854](https://github.com/YosemiteCrew/openrunic/issues/854) Promotional reviewers take over open comments when a reviewer leaves
  - [#804](https://github.com/YosemiteCrew/openrunic/issues/804) Promotional reviewers handle a US regulator letter and correct the message
  - [#812](https://github.com/YosemiteCrew/openrunic/issues/812) Medical and legal reviewers certify materials and handle code complaints
  - [#870](https://github.com/YosemiteCrew/openrunic/issues/870) Promotional reviewers keep claim references licensed, versioned and current
  - [#909](https://github.com/YosemiteCrew/openrunic/issues/909) Promotional reviewers classify non-promotional pieces and clear comparisons
- [#690](https://github.com/YosemiteCrew/openrunic/issues/690) Sales representatives prepare, run and record a visit on any device
- [#691](https://github.com/YosemiteCrew/openrunic/issues/691) Sales managers plan territories, accounts and events and coach their teams
  - [#845](https://github.com/YosemiteCrew/openrunic/issues/845) Sales operations balance territories and brand teams measure media effect
- [#692](https://github.com/YosemiteCrew/openrunic/issues/692) Representatives and inside sales reach health professionals on every channel
  - [#844](https://github.com/YosemiteCrew/openrunic/issues/844) Brand managers send campaign email through field reps to verified addresses
- [#693](https://github.com/YosemiteCrew/openrunic/issues/693) Brand and launch leads plan launches and track demand and performance
  - [#757](https://github.com/YosemiteCrew/openrunic/issues/757) Brand managers run an annual brand budget and receive field competitor reports
  - [#802](https://github.com/YosemiteCrew/openrunic/issues/802) Brand managers build approved customer segments and target lists
- [#694](https://github.com/YosemiteCrew/openrunic/issues/694) Key account and contracting teams model, negotiate and sign deals
- [#695](https://github.com/YosemiteCrew/openrunic/issues/695) Medical science liaisons prepare, present and record expert meetings
  - [#779](https://github.com/YosemiteCrew/openrunic/issues/779) Field medical scientists get explained proposals on which expert to see next
- [#696](https://github.com/YosemiteCrew/openrunic/issues/696) Medical leads plan by product, find experts and track insight and awareness
- [#697](https://github.com/YosemiteCrew/openrunic/issues/697) Medical information teams answer every channel with tracked responses
  - [#778](https://github.com/YosemiteCrew/openrunic/issues/778) Medical information teams deflect routine questions and catch duplicates
  - [#788](https://github.com/YosemiteCrew/openrunic/issues/788) Medical information teams release global content per country label
- [#698](https://github.com/YosemiteCrew/openrunic/issues/698) Medical event planners run congresses, boards and events within budget
  - [#798](https://github.com/YosemiteCrew/openrunic/issues/798) Medical events managers run the speaker bureau with per-speaker caps
  - [#913](https://github.com/YosemiteCrew/openrunic/issues/913) Independent education providers run accredited continuing medical education activities
- [#699](https://github.com/YosemiteCrew/openrunic/issues/699) Publication managers work with external authors to target deadlines
  - [#837](https://github.com/YosemiteCrew/openrunic/issues/837) Publication managers release plain language summaries alongside papers
  - [#907](https://github.com/YosemiteCrew/openrunic/issues/907) Publication managers co-write manuscripts and track the publication plan
- [#763](https://github.com/YosemiteCrew/openrunic/issues/763) Medical communications managers keep one approved set of scientific statements
- [#797](https://github.com/YosemiteCrew/openrunic/issues/797) Outside investigators apply for grants and report progress in a portal
- [#869](https://github.com/YosemiteCrew/openrunic/issues/869) Rebate analysts check payer rebate claims and run distributor credits
- [#890](https://github.com/YosemiteCrew/openrunic/issues/890) Sales operations set goals, track attainment and pay incentives fairly
- [#891](https://github.com/YosemiteCrew/openrunic/issues/891) Marketing operations manage leads and nurture non clinical audiences
- [#892](https://github.com/YosemiteCrew/openrunic/issues/892) Market access managers prepare device assessments and national HTA dossiers
- [#893](https://github.com/YosemiteCrew/openrunic/issues/893) Real world evidence scientists use wearable and app data with its provenance
- [#897](https://github.com/YosemiteCrew/openrunic/issues/897) Key account managers track deals with only prices they may offer
- [#908](https://github.com/YosemiteCrew/openrunic/issues/908) Compliance officers screen gifts and file each US state spend report
- [#910](https://github.com/YosemiteCrew/openrunic/issues/910) Sample managers reconcile practitioner samples shipped by a fulfilment service

## Across all areas

| Feature                                                | State       | For                         | Described in                                                 |
| ------------------------------------------------------ | ----------- | --------------------------- | ------------------------------------------------------------ |
| Quality system and validation                          | **Planned** | Pharma                      | [#660](https://github.com/YosemiteCrew/openrunic/issues/660) |
| Research data shared lawfully by care providers        | **Planned** | Hospitals, Patients, Pharma | [#663](https://github.com/YosemiteCrew/openrunic/issues/663) |
| Assistant suggestions that a person accepts or rejects | **Planned** | Pharma                      | [#671](https://github.com/YosemiteCrew/openrunic/issues/671) |
| Assistants of your own, connected with your own access | **Planned** | Developers, Pharma          | [#838](https://github.com/YosemiteCrew/openrunic/issues/838) |
| Records brought in from other systems, and a way out   | **Planned** | Pharma                      | [#672](https://github.com/YosemiteCrew/openrunic/issues/672) |
| One API with events, webhooks and recorded exports     | **Planned** | Developers, Pharma          | [#673](https://github.com/YosemiteCrew/openrunic/issues/673) |
| Typed client libraries and extension points            | **Planned** | Developers, Pharma          | [#780](https://github.com/YosemiteCrew/openrunic/issues/780) |
| Sandbox for the public API                             | **Planned** | Developers, Pharma          | [#839](https://github.com/YosemiteCrew/openrunic/issues/839) |
| One complete reference study as proof                  | **Planned** | Pharma                      | [#674](https://github.com/YosemiteCrew/openrunic/issues/674) |

### Quality system and validation

- [#709](https://github.com/YosemiteCrew/openrunic/issues/709) Document authors check out, generate, share and file controlled documents
- [#724](https://github.com/YosemiteCrew/openrunic/issues/724) Document controllers author, translate and issue controlled documents
  - [#865](https://github.com/YosemiteCrew/openrunic/issues/865) Document controllers route work to teams, partner approvers and translators
- [#725](https://github.com/YosemiteCrew/openrunic/issues/725) Trainers and learners run classroom, partner and mobile training
  - [#810](https://github.com/YosemiteCrew/openrunic/issues/810) Training administrators import packaged e-learning into the curriculum
  - [#866](https://github.com/YosemiteCrew/openrunic/issues/866) Training coordinators and managers keep every role and study trained on time
- [#726](https://github.com/YosemiteCrew/openrunic/issues/726) QA auditors run audits, score suppliers and log safety events
  - [#809](https://github.com/YosemiteCrew/openrunic/issues/809) QA auditors run remote audits and host client audits
- [#727](https://github.com/YosemiteCrew/openrunic/issues/727) Validation leads execute and track their own validation work paperless
- [#742](https://github.com/YosemiteCrew/openrunic/issues/742) Release managers create test environments and move configuration safely
  - [#823](https://github.com/YosemiteCrew/openrunic/issues/823) System administrators create, refresh and retire test environments safely
- [#774](https://github.com/YosemiteCrew/openrunic/issues/774) Audit programme owners qualify auditors and spot repeat findings
- [#786](https://github.com/YosemiteCrew/openrunic/issues/786) QA managers keep corrections, corrective and preventive actions apart
- [#800](https://github.com/YosemiteCrew/openrunic/issues/800) QA investigators get cited root cause and CAPA proposals from past records
- [#847](https://github.com/YosemiteCrew/openrunic/issues/847) Staff and QA managers report events, find procedures and notify partners
- [#885](https://github.com/YosemiteCrew/openrunic/issues/885) Training managers author courses with video and continuing education credit
- [#889](https://github.com/YosemiteCrew/openrunic/issues/889) QA managers explore quality metrics and build reports for review
- [#905](https://github.com/YosemiteCrew/openrunic/issues/905) QA managers triage floor events, cap extensions and review changes

### Research data shared lawfully by care providers

- [#685](https://github.com/YosemiteCrew/openrunic/issues/685) Privacy and security officers run US health privacy duties and breach notices
- [#686](https://github.com/YosemiteCrew/openrunic/issues/686) Data protection officers prove the legal route of every EU data transfer
- [#884](https://github.com/YosemiteCrew/openrunic/issues/884) Data protection officers assess compatible reuse before research export
- [#887](https://github.com/YosemiteCrew/openrunic/issues/887) Study managers get community permission before studying small groups

### Assistant suggestions that a person accepts or rejects

- [#710](https://github.com/YosemiteCrew/openrunic/issues/710) Staff ask questions about any record and get filing proposals on upload
- [#734](https://github.com/YosemiteCrew/openrunic/issues/734) AI administrators add their own assistant tasks and watch usage and cost
- [#886](https://github.com/YosemiteCrew/openrunic/issues/886) Reviewers see suggestion rationale where every sentence cites a source

### Records brought in from other systems, and a way out

- [#735](https://github.com/YosemiteCrew/openrunic/issues/735) Data stewards bulk load sites, people and products with a dry run first
- [#781](https://github.com/YosemiteCrew/openrunic/issues/781) Migration operators bring in medical inquiry history and response libraries
- [#896](https://github.com/YosemiteCrew/openrunic/issues/896) Data stewards merge two company installations after an acquisition

### One API with events, webhooks and recorded exports

- [#711](https://github.com/YosemiteCrew/openrunic/issues/711) Study managers and QA leads build reports, dashboards and scheduled sends
- [#712](https://github.com/YosemiteCrew/openrunic/issues/712) System administrators bulk load data, watch integrations and promote config
- [#713](https://github.com/YosemiteCrew/openrunic/issues/713) System administrators add fields, record types and automation without code
- [#714](https://github.com/YosemiteCrew/openrunic/issues/714) Translators and administrators manage labels, memory and translation orders
- [#759](https://github.com/YosemiteCrew/openrunic/issues/759) Help desk staff see why a user cannot sign in or open a record
  - [#840](https://github.com/YosemiteCrew/openrunic/issues/840) Help desk staff help people back into their accounts
- [#871](https://github.com/YosemiteCrew/openrunic/issues/871) Contract owners never miss a notice deadline and only authorised people sign
- [#894](https://github.com/YosemiteCrew/openrunic/issues/894) System administrators design approval workflows without code
