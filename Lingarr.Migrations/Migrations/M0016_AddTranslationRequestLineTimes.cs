using FluentMigrator;

namespace Lingarr.Migrations.Migrations;

[Migration(16)]
public class M0016_AddTranslationRequestLineTimes : Migration
{
    public override void Up()
    {
        if (!Schema.Table("translation_request_lines").Column("start_time").Exists())
        {
            Alter.Table("translation_request_lines")
                .AddColumn("start_time")
                .AsInt32()
                .Nullable();
        }

        if (!Schema.Table("translation_request_lines").Column("end_time").Exists())
        {
            Alter.Table("translation_request_lines")
                .AddColumn("end_time")
                .AsInt32()
                .Nullable();
        }
    }

    public override void Down()
    {
        Delete.Column("start_time").FromTable("translation_request_lines");
        Delete.Column("end_time").FromTable("translation_request_lines");
    }
}
