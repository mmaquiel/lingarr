using FluentMigrator;

namespace Lingarr.Migrations.Migrations;

[Migration(14)]
public class M0014_RemoveMaxConcurrentRequests : Migration
{
    public override void Up()
    {
        if (Schema.Table("settings").Exists())
        {
            Delete.FromTable("settings").Row(new { key = "max_concurrent_requests" });
        }
    }

    public override void Down()
    {
        if (Schema.Table("settings").Exists())
        {
            Insert.IntoTable("settings").Row(new { key = "max_concurrent_requests", value = "1" });
        }
    }
}
