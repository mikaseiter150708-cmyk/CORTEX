-- spec/19 §1 (phase 5): the taxonomy of about forty fields and what the No-AI classifier reads for them.
-- `fields` came with V0017 without rows (D-045: names are fixed together with the classifier). Every
-- field gets its keywords here (lower case, space-separated, plural forms written out); a field the
-- person adds (`custom = 1`) may carry its own, else its name is its keyword. The ids are fixed so a
-- field keeps its place and colour across records. A keyword with `_` is a phrase (`subject_line` is
-- "subject line").
ALTER TABLE fields ADD COLUMN keywords TEXT NULL;

INSERT INTO fields(id, name, keywords) VALUES
 (1,  'Software',        'software code coding bug bugs api database sqlite schema function functions test tests deploy build compiler crash login cache queue merge_queue git rust python javascript typescript server sync cli plugin release refactor endpoint frontend backend async thread retry dead_letter migration commit branch repo repository conflict resolver offline export filter scheduler engine'),
 (2,  'Hardware',        'hardware firmware circuit sensor sensors battery chip microcontroller voltage solder pcb device devices bluetooth usb flash bootloader'),
 (3,  'Data & AI',       'data dataset datasets embedding embeddings model models neural training prompt prompts llm statistics analytics chart charts metrics regression classifier'),
 (4,  'Design',          'design colour color colours colors layout typography font fonts logo icon icons palette mockup mockups figma interface hero image images scale spacing grid'),
 (5,  'Writing',         'point_of_view novel chapter chapters story stories ending draft drafts flashback character characters plot essay essays poem poems poetry narrator scene scenes manuscript prose chapbook archivist dialogue fiction'),
 (6,  'Literature',      'literature book books reading reader readers author authors library libraries classic classics'),
 (7,  'Business',        'business client clients contract contracts retainer kickoff scope proposal partnership customer customers sales deal deals milestone milestones contractor change_request bakery studio'),
 (8,  'Marketing',       'marketing subscriber subscribers newsletter subject_line audience campaign campaigns brand launch seo social linkedin open_rate signup signups funnel'),
 (9,  'Finance',         'finance tax taxes vat budget budgets pension invoice invoices invoicing money salary savings expense expenses accounting interest revenue churn pricing price prices discount tier tiers upgrade fee fees'),
 (10, 'Law',             'law legal clause clauses licence license gdpr liability court lawyer terms copyright regulation compliance'),
 (11, 'Medicine',        'medicine medical doctor physio physiotherapy knee allergy allergies symptom symptoms diagnosis treatment medication exam eye eyes pain therapy clinic appointment prescription'),
 (12, 'Health',          'health sleep sleeping rest diet nutrition stress wellbeing meditation tired energy caffeine'),
 (13, 'Sport',           'sport sports running race interval intervals shoes marathon workout pace tempo training stretch strength fitness'),
 (14, 'Research',        'research thesis citation citations method methods study studies paper papers professor university lecture literature_review interviews survey hypothesis'),
 (15, 'Career',          'career resume job jobs application applications interview interviews portfolio hourly_rate trial_task recruiter hiring cover_letter'),
 (16, 'Home',            'home kitchen renovation moving apartment furniture flat landlord cabinet cabinets tiles worktop boxes rent'),
 (17, 'Architecture',    'architecture construction wall walls floor floors plumbing electrician plaster beam roof window windows'),
 (18, 'Gardening',       'garden gardening plant plants seed seeds soil tomato tomatoes compost watering bloom beds herbs'),
 (19, 'Crafts',          'craft crafts wood plank planks shelf shelves bookshelf saw drill screw screws glue sanding varnish'),
 (20, 'Mechanics',       'mechanics bike bicycle chain brake brakes gear gears tyre tyres tire tires car engine repair bolt bolts'),
 (21, 'Speaking',        'talk talks slide slides slide_deck speaker_notes presentation keynote conference rehearsal stage'),
 (22, 'Music',           'music song songs melody chord chords guitar piano album rhythm'),
 (23, 'Film',            'film films video videos footage editing shot shots camera render renders cinema'),
 (24, 'Photography',     'photography photo photos lens exposure aperture shutter print prints'),
 (25, 'Physics',         'physics energy force quantum particle particles velocity gravity thermodynamics entropy optics wave waves'),
 (26, 'Mathematics',     'mathematics math maths equation equations proof proofs theorem probability algebra geometry matrix calculus'),
 (27, 'Chemistry',       'chemistry molecule molecules reaction compound compounds acid solvent'),
 (28, 'Biology',         'biology cell cells gene genes dna evolution organism organisms species protein'),
 (29, 'Psychology',      'psychology habit habits motivation emotion emotions cognitive behaviour behavior anxiety procrastination'),
 (30, 'Philosophy',      'philosophy ethics ethical meaning truth consciousness argument arguments stoic virtue'),
 (31, 'History',         'history historical century centuries war ancient medieval archive archives'),
 (32, 'Politics',        'politics election elections policy policies government democracy society vote'),
 (33, 'Economics',       'economics economy market markets inflation supply demand gdp trade'),
 (34, 'Languages',       'language languages grammar vocabulary translation translate german french spanish italian'),
 (35, 'Travel',          'travel trip trips flight flights hotel hotels train booking itinerary journey'),
 (36, 'Food',            'food recipe recipes cook cooking bake baking dough bread oven ingredient ingredients'),
 (37, 'Family',          'family kids children partner friend friends wedding birthday parents'),
 (38, 'Environment',     'environment climate carbon emissions solar recycling sustainability'),
 (39, 'Games',           'game games gaming player players level levels quest roblox'),
 (40, 'Security',        'security password passwords encryption privacy signing certificate certificates vulnerability auth token tokens keychain'),
 (41, 'Management',      'management roadmap sprint deadline deadlines priorities priority backlog planning schedule standup');
