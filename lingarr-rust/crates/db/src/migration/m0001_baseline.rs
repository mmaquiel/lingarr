//! Frozen version 1 schema and seeds (07; 09 decision 12).
//! Later model/catalogue changes belong in a new numbered migration.
use sea_orm_migration::prelude::*;

// Keep these literals independent of the live settings catalogue.
pub(crate) const SEEDS: &[(&str, &str)] = &[
    // Integrations
    ("radarr_url", ""),
    ("radarr_api_key", ""),
    ("radarr_default_include", "true"),
    ("radarr_settings_completed", "false"),
    ("sonarr_url", ""),
    ("sonarr_api_key", ""),
    ("sonarr_default_include", "true"),
    ("sonarr_settings_completed", "false"),
    // Languages & service
    ("source_languages", "[]"),
    ("target_languages", "[]"),
    ("service_type", r#"["openai"]"#),
    ("language_code_format", "false"),
    ("locale", "en"),
    ("theme", "lingarr"),
    // Per provider
    ("openai_model", ""),
    ("openai_api_key", ""),
    ("openai_request_template", ""),
    ("anthropic_model", ""),
    ("anthropic_api_key", ""),
    ("anthropic_version", ""),
    ("anthropic_request_template", ""),
    ("gemini_model", ""),
    ("gemini_api_key", ""),
    ("gemini_request_template", ""),
    ("deepseek_model", ""),
    ("deepseek_api_key", ""),
    ("deepseek_request_template", ""),
    ("local_ai_model", ""),
    ("local_ai_endpoint", ""),
    ("local_ai_api_key", ""),
    ("local_ai_chat_request_template", ""),
    ("local_ai_generate_request_template", ""),
    // AI prompts
    (
        "ai_prompt",
        "Translate from {sourceLanguage} to {targetLanguage}, preserving the tone and meaning without censoring the content. Adjust punctuation as needed to make the translation sound natural. Provide only the translated text as output, with no additional comments.",
    ),
    ("ai_context_prompt_enabled", "false"),
    (
        "ai_context_prompt",
        "Use the CONTEXT to translate the TARGET line.\n\n[TARGET] {lineToTranslate}\n\n[CONTEXT]\n{contextBefore}\n{lineToTranslate}\n{contextAfter}\n[/CONTEXT]",
    ),
    ("ai_context_before", "2"),
    ("ai_context_after", "2"),
    ("ai_translated_before", "2"),
    // Request behaviour
    ("use_batch_translation", "false"),
    ("max_batch_size", "0"),
    ("request_timeout", "5"),
    ("max_retries", "5"),
    ("retry_delay", "1"),
    ("retry_delay_multiplier", "2"),
    ("navigate_to_details_on_request", "true"),
    // Subtitle output
    ("fix_overlapping_subtitles", "false"),
    ("strip_subtitle_formatting", "false"),
    ("preserve_line_breaks", "false"),
    ("add_translator_info", "false"),
    ("remove_language_tag", "false"),
    ("use_subtitle_tagging", "false"),
    ("subtitle_tag", "lingarr"),
    ("ignore_captions", "false"),
    // Validation
    ("subtitle_validation_enabled", "false"),
    ("subtitle_validation_maxfilesizebytes", "1048576"),
    ("subtitle_validation_maxsubtitlelength", "500"),
    ("subtitle_validation_minsubtitlelength", "2"),
    ("subtitle_validation_mindurationms", "500"),
    ("subtitle_validation_maxdurationsecs", "10"),
    // Automation
    ("automation_enabled", "false"),
    ("translation_schedule", "0 4 * * *"),
    ("max_translations_per_run", "10"),
    ("translation_cycle", "false"),
    ("movie_schedule", "0 4 * * *"),
    ("show_schedule", "0 4 * * *"),
    ("movie_age_threshold", "0"),
    ("show_age_threshold", "0"),
    // Auth
    ("auth_enabled", "false"),
    ("onboarding_completed", "false"),
    ("api_key", ""),
];

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("settings"))
                    .col(
                        ColumnDef::new(Alias::new("key"))
                            .string_len(255)
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Alias::new("value")).text().not_null())
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("movies"))
                    .col(
                        ColumnDef::new(Alias::new("id"))
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Alias::new("radarr_id")).integer().not_null())
                    .col(ColumnDef::new(Alias::new("title")).text().not_null())
                    .col(ColumnDef::new(Alias::new("file_name")).text())
                    .col(ColumnDef::new(Alias::new("path")).text())
                    .col(ColumnDef::new(Alias::new("media_hash")).text())
                    .col(ColumnDef::new(Alias::new("date_added")).timestamp_with_time_zone())
                    .col(
                        ColumnDef::new(Alias::new("include_in_translation"))
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(ColumnDef::new(Alias::new("translation_age_threshold")).integer())
                    .col(
                        ColumnDef::new(Alias::new("created_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Alias::new("updated_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("shows"))
                    .col(
                        ColumnDef::new(Alias::new("id"))
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Alias::new("sonarr_id")).integer().not_null())
                    .col(ColumnDef::new(Alias::new("title")).text().not_null())
                    .col(ColumnDef::new(Alias::new("path")).text().not_null())
                    .col(ColumnDef::new(Alias::new("date_added")).timestamp_with_time_zone())
                    .col(
                        ColumnDef::new(Alias::new("include_in_translation"))
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(ColumnDef::new(Alias::new("translation_age_threshold")).integer())
                    .col(
                        ColumnDef::new(Alias::new("created_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Alias::new("updated_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("seasons"))
                    .col(
                        ColumnDef::new(Alias::new("id"))
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(Alias::new("season_number"))
                            .integer()
                            .not_null(),
                    )
                    .col(ColumnDef::new(Alias::new("path")).text())
                    .col(ColumnDef::new(Alias::new("show_id")).integer().not_null())
                    .col(
                        ColumnDef::new(Alias::new("include_in_translation"))
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(
                        ColumnDef::new(Alias::new("created_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Alias::new("updated_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_seasons_show_id")
                            .from(Alias::new("seasons"), Alias::new("show_id"))
                            .to(Alias::new("shows"), Alias::new("id"))
                            .on_update(ForeignKeyAction::Cascade)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("episodes"))
                    .col(
                        ColumnDef::new(Alias::new("id"))
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Alias::new("sonarr_id")).integer().not_null())
                    .col(
                        ColumnDef::new(Alias::new("episode_number"))
                            .integer()
                            .not_null(),
                    )
                    .col(ColumnDef::new(Alias::new("title")).text().not_null())
                    .col(ColumnDef::new(Alias::new("file_name")).text())
                    .col(ColumnDef::new(Alias::new("path")).text())
                    .col(ColumnDef::new(Alias::new("media_hash")).text())
                    .col(ColumnDef::new(Alias::new("season_id")).integer().not_null())
                    .col(
                        ColumnDef::new(Alias::new("include_in_translation"))
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(ColumnDef::new(Alias::new("date_added")).timestamp_with_time_zone())
                    .col(
                        ColumnDef::new(Alias::new("created_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Alias::new("updated_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_episodes_season_id")
                            .from(Alias::new("episodes"), Alias::new("season_id"))
                            .to(Alias::new("seasons"), Alias::new("id"))
                            .on_update(ForeignKeyAction::Cascade)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("images"))
                    .col(
                        ColumnDef::new(Alias::new("id"))
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Alias::new("type")).text().not_null())
                    .col(ColumnDef::new(Alias::new("path")).text().not_null())
                    .col(ColumnDef::new(Alias::new("show_id")).integer())
                    .col(ColumnDef::new(Alias::new("movie_id")).integer())
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_images_show_id")
                            .from(Alias::new("images"), Alias::new("show_id"))
                            .to(Alias::new("shows"), Alias::new("id"))
                            .on_update(ForeignKeyAction::Cascade)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_images_movie_id")
                            .from(Alias::new("images"), Alias::new("movie_id"))
                            .to(Alias::new("movies"), Alias::new("id"))
                            .on_update(ForeignKeyAction::Cascade)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("path_mappings"))
                    .col(
                        ColumnDef::new(Alias::new("id"))
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Alias::new("source_path")).text().not_null())
                    .col(
                        ColumnDef::new(Alias::new("destination_path"))
                            .text()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Alias::new("media_type"))
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Alias::new("created_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Alias::new("updated_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("translation_requests"))
                    .col(
                        ColumnDef::new(Alias::new("id"))
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Alias::new("job_id")).text())
                    .col(ColumnDef::new(Alias::new("media_id")).integer())
                    .col(ColumnDef::new(Alias::new("title")).text().not_null())
                    .col(
                        ColumnDef::new(Alias::new("source_language"))
                            .text()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Alias::new("target_language"))
                            .text()
                            .not_null(),
                    )
                    .col(ColumnDef::new(Alias::new("subtitle_to_translate")).text())
                    .col(ColumnDef::new(Alias::new("translated_subtitle")).text())
                    .col(
                        ColumnDef::new(Alias::new("media_type"))
                            .integer()
                            .not_null(),
                    )
                    .col(ColumnDef::new(Alias::new("status")).integer().not_null())
                    .col(ColumnDef::new(Alias::new("completed_at")).timestamp_with_time_zone())
                    .col(ColumnDef::new(Alias::new("error_message")).text())
                    .col(ColumnDef::new(Alias::new("stack_trace")).text())
                    .col(
                        ColumnDef::new(Alias::new("created_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Alias::new("updated_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("translation_request_events"))
                    .col(
                        ColumnDef::new(Alias::new("id"))
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(Alias::new("translation_request_id"))
                            .integer()
                            .not_null(),
                    )
                    .col(ColumnDef::new(Alias::new("status")).integer().not_null())
                    .col(ColumnDef::new(Alias::new("message")).text())
                    .col(
                        ColumnDef::new(Alias::new("created_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Alias::new("updated_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_translation_request_events_translation_request_id")
                            .from(
                                Alias::new("translation_request_events"),
                                Alias::new("translation_request_id"),
                            )
                            .to(Alias::new("translation_requests"), Alias::new("id"))
                            .on_update(ForeignKeyAction::Cascade)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("translation_request_lines"))
                    .col(
                        ColumnDef::new(Alias::new("id"))
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(Alias::new("translation_request_id"))
                            .integer()
                            .not_null(),
                    )
                    .col(ColumnDef::new(Alias::new("position")).integer().not_null())
                    .col(ColumnDef::new(Alias::new("source")).text().not_null())
                    .col(ColumnDef::new(Alias::new("target")).text().not_null())
                    .col(ColumnDef::new(Alias::new("service")).string_len(50))
                    .col(ColumnDef::new(Alias::new("matched_source")).string_len(50))
                    .col(ColumnDef::new(Alias::new("matched_target")).string_len(50))
                    .col(ColumnDef::new(Alias::new("tier")).integer())
                    .col(ColumnDef::new(Alias::new("start_time")).integer())
                    .col(ColumnDef::new(Alias::new("end_time")).integer())
                    .col(
                        ColumnDef::new(Alias::new("created_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Alias::new("updated_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_translation_request_lines_translation_request_id")
                            .from(
                                Alias::new("translation_request_lines"),
                                Alias::new("translation_request_id"),
                            )
                            .to(Alias::new("translation_requests"), Alias::new("id"))
                            .on_update(ForeignKeyAction::Cascade)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("statistics"))
                    .col(
                        ColumnDef::new(Alias::new("id"))
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(Alias::new("total_lines_translated"))
                            .big_integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Alias::new("total_files_translated"))
                            .big_integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Alias::new("total_characters_translated"))
                            .big_integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Alias::new("total_movies"))
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Alias::new("total_episodes"))
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Alias::new("total_subtitles"))
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Alias::new("translations_by_media_type_json"))
                            .text()
                            .not_null()
                            .default("{}"),
                    )
                    .col(
                        ColumnDef::new(Alias::new("translations_by_service_json"))
                            .text()
                            .not_null()
                            .default("{}"),
                    )
                    .col(
                        ColumnDef::new(Alias::new("subtitles_by_language_json"))
                            .text()
                            .not_null()
                            .default("{}"),
                    )
                    .col(
                        ColumnDef::new(Alias::new("translations_by_model_json"))
                            .text()
                            .not_null()
                            .default("{}"),
                    )
                    .col(
                        ColumnDef::new(Alias::new("language_pairs_json"))
                            .text()
                            .not_null()
                            .default("{}"),
                    )
                    .col(
                        ColumnDef::new(Alias::new("created_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Alias::new("updated_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("daily_statistics"))
                    .col(
                        ColumnDef::new(Alias::new("id"))
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(Alias::new("date"))
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Alias::new("translation_count"))
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Alias::new("created_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Alias::new("updated_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("users"))
                    .col(
                        ColumnDef::new(Alias::new("id"))
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Alias::new("username")).text().not_null())
                    .col(
                        ColumnDef::new(Alias::new("password_hash"))
                            .text()
                            .not_null(),
                    )
                    .col(ColumnDef::new(Alias::new("last_login_at")).timestamp_with_time_zone())
                    .col(
                        ColumnDef::new(Alias::new("created_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("jobs"))
                    .col(
                        ColumnDef::new(Alias::new("id"))
                            .text()
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Alias::new("job_type")).text().not_null())
                    .col(ColumnDef::new(Alias::new("queue")).text().not_null())
                    .col(ColumnDef::new(Alias::new("args")).text().not_null())
                    .col(ColumnDef::new(Alias::new("state")).integer().not_null())
                    .col(ColumnDef::new(Alias::new("attempt")).integer().not_null())
                    .col(
                        ColumnDef::new(Alias::new("max_attempts"))
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Alias::new("run_at"))
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(ColumnDef::new(Alias::new("started_at")).timestamp_with_time_zone())
                    .col(ColumnDef::new(Alias::new("finished_at")).timestamp_with_time_zone())
                    .col(ColumnDef::new(Alias::new("heartbeat_at")).timestamp_with_time_zone())
                    .col(ColumnDef::new(Alias::new("error")).text())
                    .col(ColumnDef::new(Alias::new("recurring_job_id")).text())
                    .col(
                        ColumnDef::new(Alias::new("created_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Alias::new("updated_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("recurring_jobs"))
                    .col(
                        ColumnDef::new(Alias::new("id"))
                            .text()
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Alias::new("cron")).text().not_null())
                    .col(ColumnDef::new(Alias::new("queue")).text().not_null())
                    .col(ColumnDef::new(Alias::new("job_type")).text().not_null())
                    .col(ColumnDef::new(Alias::new("args")).text())
                    .col(
                        ColumnDef::new(Alias::new("time_zone"))
                            .text()
                            .not_null()
                            .default("UTC"),
                    )
                    .col(
                        ColumnDef::new(Alias::new("next_run_at"))
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(ColumnDef::new(Alias::new("last_run_at")).timestamp_with_time_zone())
                    .col(ColumnDef::new(Alias::new("last_job_id")).text())
                    .col(
                        ColumnDef::new(Alias::new("created_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Alias::new("updated_at"))
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("job_locks"))
                    .col(
                        ColumnDef::new(Alias::new("name"))
                            .text()
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Alias::new("owner")).text().not_null())
                    .col(
                        ColumnDef::new(Alias::new("locked_until"))
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("idx_seasons_show_id")
                    .table(Alias::new("seasons"))
                    .col(Alias::new("show_id"))
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("idx_episodes_season_id")
                    .table(Alias::new("episodes"))
                    .col(Alias::new("season_id"))
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("idx_images_show_id")
                    .table(Alias::new("images"))
                    .col(Alias::new("show_id"))
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("idx_images_movie_id")
                    .table(Alias::new("images"))
                    .col(Alias::new("movie_id"))
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("idx_translation_request_events_translation_request_id")
                    .table(Alias::new("translation_request_events"))
                    .col(Alias::new("translation_request_id"))
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("idx_translation_request_lines_translation_request_id")
                    .table(Alias::new("translation_request_lines"))
                    .col(Alias::new("translation_request_id"))
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("idx_jobs_state_queue_run_at")
                    .table(Alias::new("jobs"))
                    .col(Alias::new("state"))
                    .col(Alias::new("queue"))
                    .col(Alias::new("run_at"))
                    .to_owned(),
            )
            .await?;
        for &(key, value) in SEEDS {
            manager
                .exec_stmt(
                    Query::insert()
                        .into_table(Alias::new("settings"))
                        .columns([Alias::new("key"), Alias::new("value")])
                        .values_panic([key.into(), value.into()])
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }
    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(Alias::new("job_locks")).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Alias::new("recurring_jobs")).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Alias::new("jobs")).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Alias::new("users")).to_owned())
            .await?;
        manager
            .drop_table(
                Table::drop()
                    .table(Alias::new("daily_statistics"))
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(Table::drop().table(Alias::new("statistics")).to_owned())
            .await?;
        manager
            .drop_table(
                Table::drop()
                    .table(Alias::new("translation_request_lines"))
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(
                Table::drop()
                    .table(Alias::new("translation_request_events"))
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(
                Table::drop()
                    .table(Alias::new("translation_requests"))
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(Table::drop().table(Alias::new("path_mappings")).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Alias::new("images")).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Alias::new("episodes")).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Alias::new("seasons")).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Alias::new("shows")).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Alias::new("movies")).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Alias::new("settings")).to_owned())
            .await?;
        Ok(())
    }
}
