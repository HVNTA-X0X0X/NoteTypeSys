//! Every paper with its name, its group and one line about it, in the order of the picker.

use super::super::document::PaperTemplate;
use super::TemplateCategory;

macro_rules! catalog {
    ($($group:ident { $($paper:ident, $label:literal, $about:literal;)* })*) => {
        impl PaperTemplate {
            pub const ALL: [PaperTemplate; [$($(PaperTemplate::$paper),*),*].len()] =
                [$($(PaperTemplate::$paper),*),*];

            pub fn label(self) -> &'static str {
                match self { $($(PaperTemplate::$paper => $label,)*)* }
            }

            /// One line about the sheet, shown with the large preview.
            pub fn details(self) -> &'static str {
                match self { $($(PaperTemplate::$paper => $about,)*)* }
            }

            pub fn category(self) -> TemplateCategory {
                match self { $($(PaperTemplate::$paper => TemplateCategory::$group,)*)* }
            }
        }
    };
}

catalog! {
    Essentials {
        Blank, "Blank", "Nothing but paper";
        Dotted, "Dotted", "Dots every 6 mm";
        DottedFive, "Dotted 5 mm", "Dots every 5 mm";
        DottedSeven, "Dotted 7 mm", "Dots every 7 mm";
        Dotted10mm, "Dotted 1 cm", "Dots every 10 mm";
        Grid, "Squared", "5 mm squares";
        RuledNarrow, "Ruled Narrow", "Lines every 7 mm and a margin";
        RuledWide, "Ruled Wide", "Lines every 9 mm and a margin";
        RuledPlain, "Plain Lines", "Lines every 7 mm from edge to edge, no margin";
        RuledMedium, "Notebook 7 mm", "Lines every 7 mm with a heading line and a margin";
        RuledMini, "Notebook 5 mm", "Tight lines every 5 mm and a margin";
        Isometric, "Isometric", "6 mm triangles for drawing in 3D";
        IsometricDotted, "Isometric Dotted", "Dots in 6 mm triangles";
        Hexagonal, "Hexagons 7 mm", "Hexagons for organic chemistry";
        HexEighthIn, "Hexagons 1/8 in", "Small hexagons";
        HexQuarterIn, "Hexagons 1/4 in", "Medium hexagons";
        HexHalfIn, "Hexagons 1/2 in", "Large hexagons for maps and games";
        HexOneIn, "Hexagons 1 in", "Very large hexagons for maps and games";
    }
    WritingPapers {
        LinedTitle, "Lined With Title", "Title and date over lines every 8 mm";
        Cornell, "Cornell", "Cues, lined notes and a summary";
        CornellGrid, "Cornell Squared", "Cues, squared notes and a summary";
        CornellDotted, "Cornell Dotted", "Cues, dotted notes and a summary";
        SideNotes, "Side Notes", "Lines with a wide column for remarks";
        OutlineNotes, "Outline", "Lines with three steps to indent by";
        LinesAndGrid, "Lines and Squares", "Words on the left, sums and sketches on the right";
        SlideNotes, "Slides and Notes", "Three slides with lines beside them";
        TwoColumn, "Two Columns", "Terms on the left, notes on the right";
        ThreeColumn, "Three Columns", "Three lined columns";
        SingleColumn, "Single Column", "Lines every 8 mm between two margins";
        SingleColumnMix, "Sketch and Lines", "Room to draw above, lines below";
        LegalPad, "Legal Pad", "Wide lines with a double margin";
        GreggRuled, "Shorthand, 2 Columns", "Ruled for Gregg shorthand";
        PitmanRuled, "Shorthand, 3 Columns", "Ruled for Pitman shorthand";
    }
    Study {
        StudyPlanner, "Study Planner", "Subjects, tasks, due dates and what to look at again";
        ExamPrep, "Exam Prep", "Rate each topic and plan the days before the exam";
        ClassSchedule, "Class Schedule", "Monday to Friday, period by period";
        AssignmentTracker, "Assignments", "What is due when, and what came of it";
        GradeTracker, "Grades", "Results with weights and a chart";
        SemesterOverview, "Term at a Glance", "Eighteen weeks of topics, hand-ins and exams";
        TenMinutePlanner, "10-Minute Planner", "Tasks beside a day in ten-minute squares";
        PomodoroPlanner, "Focus Rounds", "Tasks with 25-minute rounds to tick off";
        FlashcardGrid, "Flashcards", "Question and answer cards";
        VocabularyList, "Vocabulary", "Word, meaning and an example";
        MistakeLog, "Mistake Log", "What went wrong beside the right answer";
        ProblemSet, "Problem Set", "Squared working room and a box for each answer";
        FormulaSheet, "Formula Sheet", "Ten formulas with room to explain them";
        KwlChart, "Know, Wonder, Learned", "Before and after a new topic";
        FrayerModel, "Word Map", "Definition, characteristics, examples and opposites";
        LabReport, "Lab Report", "From the question to the conclusion";
        EssayPlanner, "Essay Planner", "Claim, three arguments with evidence, conclusion";
        BookNotes, "Book Notes", "Summary, notes with page numbers and quotes";
        DissertationPlanner, "Thesis Milestones", "Chapters with dates and a word count chart";
    }
    Planner {
        DailyPlanner, "Daily Planner", "Schedule, top three, to-do list and notes";
        DailyTimeBlock, "Time Blocks", "A wide schedule with priorities beside it";
        DailyActionItems, "Today", "Three things that matter, tasks, calls and waiting for";
        AdhdFocus, "Focus Day", "One block at a time, with breaks and wins";
        Todos, "To-Do List", "Check boxes down the page";
        TodoPriority, "To-Do by Priority", "Must, should and could";
        BrainDump, "Brain Dump", "Get it out, then sort it";
        WeeklyPlannerMon, "Week, Monday First", "A card for each day and one for goals";
        WeeklyPlannerSun, "Week, Sunday First", "A card for each day and one for goals";
        WeeklyPlanner, "Week in Rows", "A row for each day with lines and check boxes";
        WeeklyColumns, "Week in Columns", "Seven columns with notes and check boxes";
        WeeklyHours, "Weekly Schedule", "Seven days by the hour, from 6 to 22";
        WeeklyReview, "Weekly Review", "What went well, what was hard, what comes next";
        MonthlyCalendar, "Month, Monday First", "A full page month";
        MonthlyPlannerSun, "Month, Sunday First", "A month with room for notes";
        MonthlyLog, "Monthly Log", "A line for each day beside the month's tasks";
        AllInOnePlanner, "All in One", "Month, week, to-do list and notes";
        QuarterPlanner, "Quarter", "Three months with goals and a look back";
        YearOverview, "Year at a Glance", "Twelve small months";
        FutureLog, "Future Log", "Lines for each month of the year";
    }
    Trackers {
        HabitTracker, "Habits", "A month of circles for each habit";
        MoodTracker, "Mood", "Colour each day by how it was";
        YearInPixels, "Year in Pixels", "One small square for every day of the year";
        SleepTracker, "Sleep", "When you slept and how rested you woke";
        WaterTracker, "Water and Energy", "Eight glasses and your energy, day by day";
        FoodDiary, "Food Diary", "Meals, hunger and water";
        SelfCare, "Self-Care", "Mood, water, body, mind and people";
        MedicationLog, "Medication", "Doses and times across the week";
        CycleTracker, "Cycle", "Twelve months on one page";
        WorkoutLog, "Workout", "Exercises with four sets each";
        RunningLog, "Running Log", "Routes, times and pace";
        WeightChart, "Progress Chart", "Draw a curve towards a goal";
        FiveMinuteJournal, "Five-Minute Journal", "A few lines in the morning and in the evening";
        GratitudeJournal, "Gratitude", "Three good things for each day of the week";
        DreamJournal, "Dream Journal", "The dream, who was in it and a sketch";
        TravelJournal, "Travel Journal", "A photo, the day and a moment to remember";
        ReadingLog, "Reading Log", "Books, authors and a rating";
        MovieLog, "Films and Series", "What you watched and how you liked it";
        GoalSetting, "Goals", "Three goals with reasons, steps and progress";
    }
    Home {
        MealPlanner, "Meal Planner", "Seven days of meals and what to buy";
        GroceryList, "Shopping List", "Check boxes sorted by shelf";
        RecipeCard, "Recipe", "Ingredients, steps and notes for next time";
        BakingLog, "Baking Log", "Weights, percentages, times and the result";
        BudgetPlanner, "Monthly Budget", "Planned and actual income, savings and spending";
        ExpenseTracker, "Expenses", "What you paid, when and how";
        BillTracker, "Bills", "Tick off each bill month by month";
        SubscriptionTracker, "Subscriptions", "Prices, renewals and whether to keep them";
        SavingsTracker, "Savings Goal", "Colour a circle each time you save";
        DebtPayoff, "Paying Off Debt", "Four debts with a bar to fill in";
        Ledger, "Ledger", "Date, description, debit, credit and balance";
        PackingList, "Packing List", "Everything for a trip, sorted";
        TravelItinerary, "Trip Plan", "Travel, a week of days and what to see";
        CleaningPlanner, "Cleaning Plan", "Daily, weekly, monthly and yearly jobs";
        EventPlanner, "Event Planner", "Guests, running order, jobs and costs";
    }
    Work {
        MeetingNotes, "Meeting Notes", "Notes beside decisions, tasks and open questions";
        MeetingAgenda, "Meeting Agenda", "Items with people, minutes and results";
        ProjectBrief, "Project Brief", "Problem, scope, milestones and risks";
        ProductLaunchPlan, "Launch Plan", "Four phases and their milestones";
        Kanban, "Board", "To do, doing and done with cards";
        GanttChart, "Gantt Chart", "Tasks across twelve weeks";
        RoadmapTimeline, "Roadmap", "A year of plans for five teams";
        OkrBoard, "Objectives and Results", "Three objectives with their key results";
        SmartGoals, "SMART Goal", "Make a goal specific and measurable";
        DecisionMatrix, "Decision Matrix", "Weigh up to four options";
        ProsCons, "Pros and Cons", "For, against and the decision";
        TimeSheet, "Time Sheet", "Hours by project for a week";
        ContactList, "Contacts", "Names, numbers, addresses and birthdays";
        Storyboard, "Storyboard", "Six wide frames with lines below";
        ComicPanels, "Comic", "A page of panels";
        PhoneWireframe, "Phone Screens", "Empty phones for sketching apps";
        BrowserWireframe, "Web Page", "An empty browser window for sketching sites";
    }
    Whiteboard {
        MindMapStarter, "Mind Map", "A main idea with six branches";
        FlowchartStarter, "Flowchart", "The usual shapes above a dotted board";
        SwotAnalysis, "SWOT", "Strengths, weaknesses, opportunities and threats";
        EisenhowerMatrix, "Priority Matrix", "Urgent and important, in four parts";
        BusinessModelCanvas, "Business Model", "Nine building blocks of a business";
        LeanCanvas, "Lean Canvas", "A new idea on one page";
        EmpathyMap, "Empathy Map", "What someone says, thinks, does and feels";
        UserJourneyMap, "User Journey", "Five stages from finding out to telling others";
        Retrospective, "Retrospective", "Keep, change and try";
        FiveWhys, "Five Whys", "From a problem to its cause";
        Fishbone, "Cause and Effect", "Six kinds of causes for one problem";
        VennDiagram, "Venn Diagram", "Three sets and what they share";
        SipocMap, "SIPOC", "Suppliers, inputs, process, outputs and customers";
        MarketingFunnel, "Funnel", "Five steps from seeing it to coming back";
    }
    Math {
        CoordinatePlane, "Coordinate Plane", "Numbered axes on 5 mm squares";
        FourGraphs, "Small Graphs", "Several sets of axes on one page";
        UnitCircle, "Unit Circle", "The common angles in degrees";
        PolarGraph, "Polar Graph", "Circles with a ray every 30 degrees";
        NumberLine, "Number Lines", "Rows of numbered lines";
        Graph1mm, "Graph 1 mm", "1 mm squares with a stronger line every 10 mm";
        Graph5mm, "Graph 5 mm", "5 mm squares with a stronger line every 25 mm";
        Graph10mm, "Graph 1 cm", "1 cm squares";
        GraphEighthIn, "Graph 1/8 in", "1/8 in squares with a stronger line every inch";
        GraphQuarterIn, "Graph 1/4 in", "1/4 in squares with a stronger line every inch";
        SemiLog, "Semi-Log", "Logarithmic upwards, even across";
        LogLog, "Log-Log", "Logarithmic both ways";
        EngineeringGrid, "Engineering Pad", "Framed 5 mm squares with a heading";
    }
    Languages {
        HandwritingPractice, "Handwriting", "Three lines to guide letters";
        CalligraphySlant, "Calligraphy", "Slanted guides for pointed pens";
        HanziGrid, "Chinese Characters", "14 mm squares with guides";
        GenkouYoushi, "Japanese Manuscript", "Genkoyoshi squares";
        HangulGrid, "Korean Syllables", "13 mm squares with guides";
    }
    Music {
        MusicStaff, "Staves", "Five-line staves";
        GrandStaff, "Piano", "Treble and bass staves in pairs";
        LyricsChords, "Lyrics and Chords", "A band for chords over each line";
        ChordCharts, "Guitar Chords", "Empty chord charts";
        GuitarTab, "Guitar Tab", "Six-line tablature";
        GuitarScore, "Guitar Score", "A staff over its tablature";
        DrumTab, "Drums", "Six voices across sixteen steps";
    }
}
