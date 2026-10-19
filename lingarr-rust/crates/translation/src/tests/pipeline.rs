use super::*;

macro_rules! individual_case {
    ($name:ident,$settings:expr,$input:expr,$reply:expr,$calls:expr,$expected:expr) => {
        #[tokio::test]
        async fn $name() {
            for db in test_databases().await.unwrap() {
                let svc = fake();
                let response = response(svc.clone(), $reply, MatchTier::Exact);
                let h = Harness::new(&db, $settings, factory(response));
                let mut document = doc(vec![cue(1, 1000, 2000, $input)]);
                h.individual(&mut document).await;
                assert_eq!(
                    svc.calls()
                        .iter()
                        .map(|r| r.text.as_str())
                        .collect::<Vec<_>>(),
                    $calls
                );
                assert_eq!(document.items[0].translated_lines, $expected);
                db.close().await.unwrap();
            }
        }
    };
}
// 05 §7.2; C#: TranslateSubtitles_SingleLine_TranslatesAsOneCallAndReturnsOneLine.
individual_case!(
    single_line,
    &[],
    &["hello"],
    Some("hola"),
    vec!["hello"],
    vec!["hola"]
);
// 05 §7.2; C#: TranslateSubtitles_MultiLinePreserveOff_MergesIntoOneCallAndReturnsOneLine.
individual_case!(
    multiline_merged,
    &[],
    &["hello", "world"],
    Some("hola mundo"),
    vec!["hello world"],
    vec!["hola mundo"]
);
// 05 §7.2; C#: TranslateSubtitles_MultiLinePreserveOn_TranslatesEachLineSeparately.
individual_case!(
    multiline_preserved,
    &[(settings::PRESERVE_LINE_BREAKS, "true")],
    &["hello", "world"],
    None,
    vec!["hello", "world"],
    vec!["tr:hello", "tr:world"]
);
// 05 §7.2; C#: TranslateSubtitles_PreserveOnPerLineTranslationWithEmbeddedNewline_KeepsModelOutputVerbatim.
individual_case!(
    preserve_model_newlines,
    &[(settings::PRESERVE_LINE_BREAKS, "true")],
    &["hello", "world"],
    Some("ho\nla"),
    vec!["hello", "world"],
    vec!["ho\nla", "ho\nla"]
);
// 05 §7.2; C#: TranslateSubtitles_WhitespaceLine_SkipsTranslationAndPassesThrough.
individual_case!(
    blank_unit_passthrough,
    &[(settings::PRESERVE_LINE_BREAKS, "true")],
    &["", "world"],
    None,
    vec!["world"],
    vec!["", "tr:world"]
);
// 05 §7.2; C#: TranslateSubtitles_MultiLinePreserveOffStripOn_RewrapsLongTranslation.
#[tokio::test]
async fn individual_wraps_42_characters() {
    for db in test_databases().await.unwrap() {
        let svc = fake();
        let text = "Esta es una traducción bastante larga que sin duda excederá el límite de cuarenta y dos caracteres";
        let h = Harness::new(
            &db,
            &[(settings::STRIP_SUBTITLE_FORMATTING, "true")],
            factory(response(svc.clone(), Some(text), MatchTier::Exact)),
        );
        let mut d = doc(vec![cue(1, 0, 1000, &["<b>line a</b>", "line b"])]);
        h.individual(&mut d).await;
        assert_eq!(svc.calls()[0].text, "line a line b");
        assert!(d.items[0].translated_lines.len() > 1);
        assert!(
            d.items[0]
                .translated_lines
                .iter()
                .all(|s| s.encode_utf16().count() <= 42)
        );
        db.close().await.unwrap();
    }
}
// 05 §7.2; C#: TranslateSubtitles_FullyBlankSubtitle_DoesNotEmitLineButAdvancesProgress;
// TranslateSubtitles_ExcludedFromTranslation_SkipsTranslationPassesThroughAndAdvancesProgress.
#[tokio::test]
async fn blank_and_karaoke_skip_line_events_but_advance_progress() {
    for db in test_databases().await.unwrap() {
        for excluded in [false, true] {
            let svc = fake();
            let h = Harness::new(&db, &[], factory(svc.clone()));
            let mut rx = h.bus.subscribe();
            let mut item = cue(2, 2000, 3000, &[if excluded { "karaoke" } else { "   " }]);
            item.exclude_from_translation = excluded;
            let mut d = doc(vec![cue(1, 0, 1000, &["hello"]), item]);
            let id = h.individual(&mut d).await;
            assert_eq!(svc.calls().len(), 1);
            assert_eq!(
                d.items[1].translated_lines,
                if excluded {
                    vec!["karaoke"]
                } else {
                    vec!["   "]
                }
            );
            let events = drain(&mut rx);
            assert_eq!(
                events
                    .iter()
                    .filter(|e| matches!(e, Event::LineTranslated(_)))
                    .count(),
                1
            );
            assert_eq!(
                events
                    .iter()
                    .filter(|e| matches!(e,Event::RequestProgress(p) if p.progress==100))
                    .count(),
                1
            );
            assert_eq!(h.service.get(id).await.unwrap().lines.len(), 1);
        }
        db.close().await.unwrap();
    }
}
// 05 §7.2 duplicate cache; C#: TranslateSubtitles_StackedDuplicates_TranslatesOnceAndReusesResult;
// TranslateSubtitles_SameTextDifferentTimes_TranslatesEachIndependently;
// TranslateSubtitles_KaraokeSweepChain_TranslatesOnceAndReusesResult;
// TranslateSubtitles_NoDuplicates_TranslatesEvery;
// TranslateSubtitles_SameTimestampDifferentText_TranslatesEachIndependently.
#[tokio::test]
async fn duplicate_cache_window_and_chain_extension() {
    for db in test_databases().await.unwrap() {
        for (items, expected) in [
            (
                vec![
                    cue(1, 1000, 2000, &["Hello"]),
                    cue(2, 1000, 2000, &["Hello"]),
                    cue(3, 1000, 2000, &["Hello"]),
                ],
                1,
            ),
            (
                vec![
                    cue(1, 1000, 2000, &["Yes"]),
                    cue(2, 5000, 6000, &["Yes"]),
                    cue(3, 9000, 10000, &["Yes"]),
                ],
                3,
            ),
            (
                vec![
                    cue(1, 0, 3800, &["lyric"]),
                    cue(2, 0, 40, &["lyric"]),
                    cue(3, 40, 90, &["lyric"]),
                    cue(4, 90, 3750, &["lyric"]),
                    cue(5, 3750, 3800, &["lyric"]),
                ],
                1,
            ),
            (
                vec![
                    cue(1, 1000, 2000, &["Hello"]),
                    cue(2, 3000, 4000, &["World"]),
                    cue(3, 5000, 6000, &["How are you?"]),
                ],
                3,
            ),
            (
                vec![
                    cue(1, 1000, 2000, &["Run!"]),
                    cue(2, 1000, 2000, &["Watch out!"]),
                ],
                2,
            ),
            // Boundary <=1000 hits; the next occurrence beyond it misses.
            (
                vec![
                    cue(1, 0, 1000, &["same"]),
                    cue(2, 2000, 3000, &["same"]),
                    cue(3, 4001, 5000, &["same"]),
                ],
                2,
            ),
        ] {
            let svc = fake();
            let h = Harness::new(&db, &[], factory(svc.clone()));
            let mut d = doc(items);
            let count = d.items.len();
            let id = h.individual(&mut d).await;
            assert_eq!(svc.calls().len(), expected);
            assert_eq!(h.service.get(id).await.unwrap().lines.len(), count);
        }
        db.close().await.unwrap();
    }
}
// 05 §7.2; C#: TranslateSubtitles_ContextWindows_SkipDuplicateChainNeighbors;
// TranslateSubtitles_WithTranslatedBefore_PassesPriorTranslatedLines;
// TranslateSubtitles_WithTranslatedBeforeZero_PassesNoTranslatedLines.
#[tokio::test]
async fn context_counts_logical_neighbors() {
    for db in test_databases().await.unwrap() {
        for enabled in [false, true] {
            let svc = fake();
            let h = Harness::new(
                &db,
                &[
                    (
                        settings::AI_CONTEXT_PROMPT_ENABLED,
                        if enabled { "true" } else { "false" },
                    ),
                    (settings::AI_CONTEXT_BEFORE, "2"),
                    (settings::AI_CONTEXT_AFTER, "2"),
                    (settings::AI_TRANSLATED_BEFORE, "2"),
                ],
                factory(svc.clone()),
            );
            let mut items = Vec::new();
            for (i, text) in ["first", "second", "middle", "fourth", "fifth"]
                .iter()
                .enumerate()
            {
                items.push(cue(
                    i as i32 * 2 + 1,
                    i as i64 * 2000,
                    (i as i64 + 1) * 2000,
                    &[text],
                ));
                items.push(cue(
                    i as i32 * 2 + 2,
                    (i as i64 + 1) * 2000,
                    (i as i64 + 1) * 2000,
                    &[text],
                ));
            }
            let mut d = doc(items);
            h.individual(&mut d).await;
            let calls = svc.calls();
            assert_eq!(calls.len(), 5);
            let middle = &calls[2];
            assert_eq!(
                middle.context_before,
                if enabled {
                    vec!["first", "second"]
                } else {
                    vec![]
                }
            );
            assert_eq!(
                middle.context_after,
                if enabled {
                    vec!["fourth", "fifth"]
                } else {
                    vec![]
                }
            );
            assert_eq!(
                middle.translated_before,
                if enabled {
                    vec!["tr:first", "tr:second"]
                } else {
                    vec![]
                }
            );
        }
        db.close().await.unwrap();
    }
}

macro_rules! batch_case {
    ($name:ident,$settings:expr,$reply:expr,$missing:expr,$expected_input:expr,$expected:expr) => {
        #[tokio::test]
        async fn $name() {
            for db in test_databases().await.unwrap() {
                let svc = fake();
                let mut response = ResponseService {
                    fake: svc.clone(),
                    pair: Some(LanguagePair {
                        source: "en".into(),
                        target: "nl".into(),
                        tier: MatchTier::Exact,
                    }),
                    response: $reply.map(str::to_owned),
                    missing: $missing,
                };
                // Keep the wrapper local so the core fake remains inspectable.
                response.missing = $missing;
                let h = Harness::new(&db, $settings, factory(Arc::new(response)));
                let mut d = doc(vec![cue(1, 1000, 2000, &["hello", "world"])]);
                h.batch(&mut d).await;
                assert_eq!(svc.batch_calls()[0][0].line, $expected_input);
                assert_eq!(d.items[0].translated_lines, $expected);
                db.close().await.unwrap();
            }
        }
    };
}
// 05 §7.3; C#: ProcessSubtitleBatch_PreserveOff_JoinsWithSpaceAndReturnsSingleLine.
batch_case!(
    batch_merges_lines,
    &[],
    Some("hola mundo"),
    false,
    "hello world",
    vec!["hola mundo"]
);
// 05 §7.3; C#: ProcessSubtitleBatch_PreserveOnMultiLine_JoinsWithNewlineAndSplitsBack.
batch_case!(
    batch_preserves_lines,
    &[(settings::PRESERVE_LINE_BREAKS, "true")],
    Some("hola\nmundo"),
    false,
    "hello\nworld",
    vec!["hola", "mundo"]
);
// 05 §7.3; C#: ProcessSubtitleBatch_PreserveOnButLineCountMismatch_CollapsesToSingleLine.
batch_case!(
    batch_line_count_mismatch,
    &[(settings::PRESERVE_LINE_BREAKS, "true")],
    Some("hola\nmundo\nextra"),
    false,
    "hello\nworld",
    vec!["hola mundo extra"]
);
// 05 §7.3; C#: ProcessSubtitleBatch_MissingTranslation_FallsBackToOriginalLines.
batch_case!(
    batch_missing_position,
    &[],
    Some("unused"),
    true,
    "hello world",
    vec!["hello", "world"]
);
// 05 §7.3; C#: ProcessSubtitleBatch_PreserveOffStripOnMultiLine_RewrapsLongTranslation.
#[tokio::test]
async fn batch_wraps_strips_and_preserves_breaks() {
    for db in test_databases().await.unwrap() {
        let text = "<b>Esta es una traducción bastante larga que sin duda excederá el límite de cuarenta y dos caracteres</b>";
        let h = Harness::new(
            &db,
            &[(settings::STRIP_SUBTITLE_FORMATTING, "true")],
            factory(response(fake(), Some(text), MatchTier::Exact)),
        );
        let mut d = doc(vec![cue(1, 0, 1000, &["line a", "line b"])]);
        h.batch(&mut d).await;
        assert!(d.items[0].translated_lines.len() > 1);
        assert!(
            d.items[0]
                .translated_lines
                .iter()
                .all(|s| s.encode_utf16().count() <= 42 && !s.contains('<'))
        );
        let h = Harness::new(
            &db,
            &[
                (settings::STRIP_SUBTITLE_FORMATTING, "true"),
                (settings::PRESERVE_LINE_BREAKS, "true"),
            ],
            factory(response(
                fake(),
                Some("<b>hola</b>\n<i>mundo</i>"),
                MatchTier::Exact,
            )),
        );
        let mut d = doc(vec![cue(1, 0, 1000, &["line a", "line b"])]);
        h.batch(&mut d).await;
        assert_eq!(d.items[0].translated_lines, vec!["hola", "mundo"]);
        db.close().await.unwrap();
    }
}
// 05 §7.3: chunk defaults, nonpositive sizes, resumed positions and karaoke bypass.
#[tokio::test]
async fn batch_chunking_and_invalid_sizes() {
    for db in test_databases().await.unwrap() {
        for (size, lengths) in [
            ("2", vec![1, 2, 1]),
            ("0", vec![4]),
            ("-5", vec![4]),
            ("broken", vec![4]),
        ] {
            let svc = fake();
            let h = Harness::new(
                &db,
                &[(settings::MAX_BATCH_SIZE, size)],
                factory(svc.clone()),
            );
            let mut d = doc((0..5)
                .map(|i| cue(i + 1, i as i64 * 1000, (i as i64 + 1) * 1000, &["same"]))
                .collect());
            d.items[0].translated_lines = vec!["resumed".into()];
            d.items[1].exclude_from_translation = true;
            let id = h.batch(&mut d).await;
            assert_eq!(
                svc.batch_calls().iter().map(Vec::len).collect::<Vec<_>>(),
                lengths
            );
            let rows = h.service.get(id).await.unwrap().lines;
            assert_eq!(rows.len(), 4);
            assert_eq!(rows[0].start_time, Some(1000));
            assert_eq!(rows[0].end_time, Some(2000));
            assert_eq!(d.items[0].translated_lines, vec!["resumed"]);
            assert_eq!(d.items[1].translated_lines, vec!["tr:same"]);
        }
        db.close().await.unwrap();
    }
}
// 05 §7.6; C#: TranslateSubtitleLine_PrefersExactMatchOverNeutralFallback;
// TranslateSubtitleLine_SameTierBreaksTiesByChainOrder;
// TranslateSubtitleLine_FallbackMatchSurfacesMatchedCodesOnEmittedLine;
// TranslateSubtitleLine_NoServiceSupportsPair_Throws.
#[tokio::test]
async fn fallback_sorts_tier_then_chain_and_persists_match() {
    for db in test_databases().await.unwrap() {
        for primary_tier in [MatchTier::Exact, MatchTier::NeutralEquivalent] {
            let first = fake();
            let second =
                Arc::new(FakeTranslationService::new(ProviderId::Anthropic).with_prefix("second:"));
            let fac = Arc::new(
                Factory::default()
                    .with(response(first.clone(), None, primary_tier))
                    .with(response(second.clone(), None, MatchTier::Exact)),
            );
            let h = Harness::new(
                &db,
                &[(settings::SERVICE_TYPE, "[\"openai\",\"anthropic\"]")],
                fac,
            );
            let mut d = doc(vec![cue(1, 0, 1000, &["hello"])]);
            h.individual(&mut d).await;
            assert_eq!(
                first.calls().len(),
                usize::from(primary_tier == MatchTier::Exact)
            );
            assert_eq!(
                second.calls().len(),
                usize::from(primary_tier != MatchTier::Exact)
            );
        }
        let first = Arc::new(FakeTranslationService::new(ProviderId::OpenAi).failing(1));
        let second =
            Arc::new(FakeTranslationService::new(ProviderId::Anthropic).with_prefix("fallback:"));
        let pair = LanguagePair {
            source: "eng".into(),
            target: "nld".into(),
            tier: MatchTier::AliasEquivalent,
        };
        let fallback = Arc::new(ResponseService {
            fake: second.clone(),
            pair: Some(pair),
            response: None,
            missing: false,
        });
        let h = Harness::new(
            &db,
            &[(settings::SERVICE_TYPE, "[\"openai\",\"anthropic\"]")],
            Arc::new(Factory::default().with(first.clone()).with(fallback)),
        );
        let mut rx = h.bus.subscribe();
        let mut d = doc(vec![cue(1, 0, 1000, &["hello"])]);
        let id = h.individual(&mut d).await;
        assert_eq!(first.calls().len(), 1);
        assert_eq!(second.calls()[0].source, "eng");
        assert_eq!(second.calls()[0].target, "nld");
        assert!(drain(&mut rx).iter().any(|e|matches!(e,Event::LineTranslated(l) if l.tier==Some(MatchTier::AliasEquivalent)&&l.matched_source.as_deref()==Some("eng"))));
        let saved = lines::Entity::find()
            .filter(lines::Column::TranslationRequestId.eq(id))
            .one(db.db())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(saved.matched_target.as_deref(), Some("nld"));
        let blocked =
            Arc::new(FakeTranslationService::new(ProviderId::OpenAi).without_language("nl"));
        let h = Harness::new(&db, &[], factory(blocked.clone()));
        let id = h.create(&doc(vec![cue(1, 0, 1000, &["hello"])])).await;
        assert!(h.run(id).await.unwrap_err().to_string().contains("skipped"));
        assert!(blocked.calls().is_empty());
        db.close().await.unwrap();
    }
}
// 05 §7.3, §7.6: a failing batch falls back; all failures preserve the cause.
#[tokio::test]
async fn fallback_batch_and_total_failure() {
    for db in test_databases().await.unwrap() {
        for batch in [false, true] {
            let first = Arc::new(FakeTranslationService::new(ProviderId::OpenAi).failing(10));
            let second =
                Arc::new(FakeTranslationService::new(ProviderId::Anthropic).with_prefix("second:"));
            let h = Harness::new(
                &db,
                &[
                    (settings::SERVICE_TYPE, "[\"openai\",\"anthropic\"]"),
                    (
                        settings::USE_BATCH_TRANSLATION,
                        if batch { "true" } else { "false" },
                    ),
                ],
                Arc::new(Factory::default().with(first.clone()).with(second.clone())),
            );
            let id = h
                .create(&doc(vec![
                    cue(1, 1000, 2000, &["hello"]),
                    cue(2, 3000, 4000, &["world"]),
                ]))
                .await;
            h.run(id).await.unwrap();
            assert_eq!(
                h.service.get(id).await.unwrap().lines[0].service.as_deref(),
                Some("anthropic")
            );
            assert_eq!(
                h.service
                    .statistics()
                    .get()
                    .await
                    .unwrap()
                    .translations_by_service
                    .get("openai"),
                Some(&if batch { 2 } else { 1 })
            );
        }
        let failing = Arc::new(FakeTranslationService::new(ProviderId::OpenAi).failing(10));
        let h = Harness::new(&db, &[], factory(failing));
        let id = h.create(&doc(vec![cue(1, 1000, 2000, &["hello"])])).await;
        assert!(
            h.run(id)
                .await
                .unwrap_err()
                .to_string()
                .contains("All configured translation services failed")
        );
        let row = h.service.get(id).await.unwrap();
        assert_eq!(row.status, TranslationStatus::Failed);
        assert!(row.stack_trace.unwrap().contains("fake failure"));
        db.close().await.unwrap();
    }
}
