#:property JsonSerializerIsReflectionEnabledByDefault=true
using System.Globalization;
using System.Text.Json;
var list = CultureInfo.GetCultures(CultureTypes.AllCultures)
    .Where(c => !string.IsNullOrEmpty(c.Name))
    .Select(c => new {
        name = c.Name,
        englishName = c.EnglishName,
        twoLetter = c.TwoLetterISOLanguageName,
        threeLetter = c.ThreeLetterISOLanguageName,
        parent = c.Parent.Name,
        isNeutral = c.IsNeutralCulture
    })
    .OrderBy(c => c.name, StringComparer.Ordinal);
Console.WriteLine(JsonSerializer.Serialize(new { icu = Environment.Version.ToString(), cultures = list }, new JsonSerializerOptions { WriteIndented = true }));
