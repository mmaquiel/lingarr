using FluentMigrator;

namespace Lingarr.Migrations.Migrations;

[Migration(15)]
public class M0015_SeedAiTranslatedBefore : Migration
{
    public override void Up()
    {
        if (Schema.Table("settings").Exists())
        {
            Insert.IntoTable("settings").Row(new { key = "ai_translated_before", value = "2" });
        }
    }

    public override void Down()
    {
        Delete.FromTable("settings").Row(new { key = "ai_translated_before" });
    }
}
