# Embedded Subtitle List Display Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show embedded MKV subtitle tracks as pills in the Movies and TV Shows "Subtitle" list columns (currently they only show sidecar `.srt`/`.ass`/`.ssa` files), visually distinguished from sidecar-file pills.

**Architecture:** Add a directory-level `SubtitleService.GetSubtitles(string path)` overload that scans a directory for `.mkv` files, extracts embedded tracks via the existing `MkvSubtitleExtractor` (real ffmpeg extraction, cached to disk — same pipeline already used by the background translation job), and merges the result with the existing filesystem sidecar scan (`GetAllSubtitles`), with embedded tracks taking priority on collision. Wire this into the two list-view endpoints (`MediaService.GetMovies`, `SubtitleController.GetAllSubtitles`) in place of the filesystem-only `GetAllSubtitles`. Flag embedded `Subtitles` with a new `IsEmbedded` property and use it on the frontend to render a visually distinct pill color.

**Tech Stack:** C# / .NET 10, xUnit, Moq, Vue 3 / TypeScript, Tailwind CSS

## Global Constraints

- Extraction stays synchronous and reuses the existing `MkvSubtitleExtractor` pipeline as-is — no new probe-only code path, no changes to the translate-click flow. (per [[2026-08-14-embedded-subtitle-list-display-design]])
- No DB persistence of embedded-subtitle metadata — detection stays ephemeral/derived on every call, consistent with today's model.
- Embedded pills use `text-accent-content border-accent bg-accent`; sidecar-file pills keep `BadgeComponent`'s existing default (`cursor-pointer text-primary-content border-accent bg-secondary`). Do not use `tertiary` tokens — they collide with existing background surfaces in `EpisodeTable.vue` and `MoviePage.vue`.

---

## File Map

| Action | Path | Responsibility |
|--------|------|----------------|
| Modify | `Lingarr.Server/Models/FileSystem/Subtitles.cs` | Add `IsEmbedded` field |
| Modify | `Lingarr.Server/Services/MkvSubtitleExtractor.cs` | Set `IsEmbedded = true` on extracted subtitles |
| Modify | `Lingarr.Server.Tests/Services/MkvSubtitleExtractor/StreamSelectionTests.cs` | Test: `IsEmbedded` flag set |
| Modify | `Lingarr.Server/Interfaces/Services/ISubtitleService.cs` | Add `GetSubtitles(string path)` overload signature |
| Modify | `Lingarr.Server/Services/SubtitleService.cs` | Implement directory-level `GetSubtitles(string path)` |
| Create | `Lingarr.Server.Tests/Services/SubtitleService/DirectoryEmbeddedSubtitleTests.cs` | Tests for the new directory-level merge |
| Modify | `Lingarr.Server/Services/MediaService.cs` | `GetMovies` calls `GetSubtitles(path)` instead of `GetAllSubtitles(path)` |
| Create | `Lingarr.Server.Tests/Services/MediaServiceSubtitleTests.cs` | Test: `GetMovies` wires embedded subtitles through |
| Modify | `Lingarr.Server/Controllers/SubtitleController.cs` | `GetAllSubtitles` action calls `GetSubtitles(path)` instead of `GetAllSubtitles(path)` |
| Create | `Lingarr.Server.Tests/Controllers/SubtitleControllerTests.cs` | Test: controller action wires embedded subtitles through |
| Modify | `Lingarr.Client/src/ts/subtitle.ts` | Add `isEmbedded: boolean` to `ISubtitle` |
| Modify | `Lingarr.Client/src/pages/MoviePage.vue` | Conditional badge color for embedded pills |
| Modify | `Lingarr.Client/src/components/features/show/EpisodeTable.vue` | Conditional badge color for embedded pills |

---

## Task 1: Flag embedded subtitles with `IsEmbedded`

**Files:**
- Modify: `Lingarr.Server/Models/FileSystem/Subtitles.cs`
- Modify: `Lingarr.Server/Services/MkvSubtitleExtractor.cs`
- Modify: `Lingarr.Server.Tests/Services/MkvSubtitleExtractor/StreamSelectionTests.cs`

**Interfaces:**
- Produces: `Subtitles.IsEmbedded` (bool, default `false`) — every later task that constructs or asserts on a `Subtitles` instance uses this field.

- [ ] **Step 1: Write the failing test**

In `Lingarr.Server.Tests/Services/MkvSubtitleExtractor/StreamSelectionTests.cs`, add a new `[Fact]` inside the `StreamSelectionTests` class (after `ExtractSubtitles_ReturnsCorrectMetadataForSupportedStream`):

```csharp
[Fact]
public async Task ExtractSubtitles_SetsIsEmbeddedTrueForExtractedSubtitles()
{
    FfmpegWrapperMock.Setup(f => f.GetSubtitleStreamsAsync(It.IsAny<string>()))
        .ReturnsAsync(new List<SubtitleStreamInfo> { new(5, "subrip", "eng") });
    FfmpegWrapperMock
        .Setup(f => f.ExtractSubtitleStreamAsync(It.IsAny<string>(), It.IsAny<string>(), It.IsAny<int>()))
        .Returns(Task.CompletedTask);

    var result = await Extractor.ExtractSubtitles("/media/Movie.mkv", "Movie");

    Assert.Single(result);
    Assert.True(result[0].IsEmbedded);
}
```

- [ ] **Step 2: Run test to verify it fails**

```bash
dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj --filter "FullyQualifiedName~ExtractSubtitles_SetsIsEmbeddedTrueForExtractedSubtitles" 2>&1 | tail -20
```
Expected: FAIL — `Subtitles` has no `IsEmbedded` member, compilation error.

- [ ] **Step 3: Add `IsEmbedded` to the `Subtitles` model**

In `Lingarr.Server/Models/FileSystem/Subtitles.cs`, replace:
```csharp
namespace Lingarr.Server.Models.FileSystem;

public class Subtitles
{
    public string Path { get; set; } = string.Empty;
    public string FileName { get; set; } = string.Empty;
    public string Language { get; set; } = string.Empty;
    public string Caption { get; set; } = string.Empty;
    public string Format { get; set; } = string.Empty;
}
```
With:
```csharp
namespace Lingarr.Server.Models.FileSystem;

public class Subtitles
{
    public string Path { get; set; } = string.Empty;
    public string FileName { get; set; } = string.Empty;
    public string Language { get; set; } = string.Empty;
    public string Caption { get; set; } = string.Empty;
    public string Format { get; set; } = string.Empty;
    public bool IsEmbedded { get; set; } = false;
}
```

- [ ] **Step 4: Set `IsEmbedded = true` in `MkvSubtitleExtractor`**

In `Lingarr.Server/Services/MkvSubtitleExtractor.cs`, replace:
```csharp
                result.Add(new Subtitles
                {
                    Path = outputPath,
                    FileName = $"{mediaFileName}.{normalizedLang}",
                    Language = normalizedLang,
                    Caption = string.Empty,
                    Format = ext
                });
```
With:
```csharp
                result.Add(new Subtitles
                {
                    Path = outputPath,
                    FileName = $"{mediaFileName}.{normalizedLang}",
                    Language = normalizedLang,
                    Caption = string.Empty,
                    Format = ext,
                    IsEmbedded = true
                });
```

- [ ] **Step 5: Run test to verify it passes**

```bash
dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj --filter "FullyQualifiedName~MkvSubtitleExtractor" 2>&1 | tail -20
```
Expected: all `MkvSubtitleExtractor` tests pass (10 total, including the new one), 0 failing.

- [ ] **Step 6: Commit**

```bash
git add Lingarr.Server/Models/FileSystem/Subtitles.cs \
        Lingarr.Server/Services/MkvSubtitleExtractor.cs \
        Lingarr.Server.Tests/Services/MkvSubtitleExtractor/StreamSelectionTests.cs
git commit -m "feat: flag MKV-extracted subtitles with IsEmbedded"
```

---

## Task 2: Directory-level `SubtitleService.GetSubtitles(path)`

**Files:**
- Modify: `Lingarr.Server/Interfaces/Services/ISubtitleService.cs`
- Modify: `Lingarr.Server/Services/SubtitleService.cs`
- Create: `Lingarr.Server.Tests/Services/SubtitleService/DirectoryEmbeddedSubtitleTests.cs`

**Interfaces:**
- Consumes: `Subtitles.IsEmbedded` (Task 1), existing `SubtitleService.GetAllSubtitles(string path)`, existing `IMkvSubtitleExtractor.ExtractSubtitles(string mkvPath, string mediaFileName)`.
- Produces: `ISubtitleService.GetSubtitles(string path) : Task<List<Subtitles>>` — a directory-level merge of embedded + filesystem subtitles, embedded winning on `(FileName, Language)` collision. Tasks 3 and 4 call this exact method.

- [ ] **Step 1: Write the failing tests**

Create `Lingarr.Server.Tests/Services/SubtitleService/DirectoryEmbeddedSubtitleTests.cs`:

```csharp
using System;
using System.Collections.Generic;
using System.IO;
using System.Threading.Tasks;
using Lingarr.Server.Interfaces.Services;
using Lingarr.Server.Models.FileSystem;
using Microsoft.Extensions.Logging;
using Moq;
using Xunit;

namespace Lingarr.Server.Tests.Services.SubtitleService;

public class DirectoryEmbeddedSubtitleTests : IDisposable
{
    private readonly Mock<IMkvSubtitleExtractor> _mkvExtractorMock;
    private readonly Lingarr.Server.Services.SubtitleService _service;
    private readonly string _tempDir;

    public DirectoryEmbeddedSubtitleTests()
    {
        _mkvExtractorMock = new Mock<IMkvSubtitleExtractor>();
        var loggerMock = new Mock<ILogger<Lingarr.Server.Services.SubtitleService>>();
        var languageCodeService = new LanguageCodeService();
        _service = new Lingarr.Server.Services.SubtitleService(
            loggerMock.Object, languageCodeService, _mkvExtractorMock.Object);
        _tempDir = Path.Combine(Path.GetTempPath(), Path.GetRandomFileName());
        Directory.CreateDirectory(_tempDir);
    }

    [Fact]
    public async Task GetSubtitles_Directory_ReturnsEmbeddedSubtitlesWhenNoSidecars()
    {
        var mkvPath = Path.Combine(_tempDir, "Movie.mkv");
        await File.WriteAllTextAsync(mkvPath, string.Empty);

        _mkvExtractorMock
            .Setup(e => e.ExtractSubtitles(mkvPath, "Movie"))
            .ReturnsAsync(new List<Subtitles>
            {
                new() { Path = "/cache/Movie.en.srt", FileName = "Movie.en", Language = "en", Format = ".srt", Caption = "", IsEmbedded = true }
            });

        var result = await _service.GetSubtitles(_tempDir);

        Assert.Single(result);
        Assert.True(result[0].IsEmbedded);
        Assert.Equal("en", result[0].Language);
    }

    [Fact]
    public async Task GetSubtitles_Directory_EmbeddedWinsOverIdenticallyNamedSidecar()
    {
        var mkvPath = Path.Combine(_tempDir, "Movie.mkv");
        await File.WriteAllTextAsync(mkvPath, string.Empty);
        await File.WriteAllTextAsync(
            Path.Combine(_tempDir, "Movie.en.srt"),
            "1\n00:00:01,000 --> 00:00:02,000\nFilesystem\n");

        _mkvExtractorMock
            .Setup(e => e.ExtractSubtitles(mkvPath, "Movie"))
            .ReturnsAsync(new List<Subtitles>
            {
                new() { Path = "/cache/Movie.en.srt", FileName = "Movie.en", Language = "en", Format = ".srt", Caption = "", IsEmbedded = true }
            });

        var result = await _service.GetSubtitles(_tempDir);

        Assert.Single(result);
        Assert.Equal("/cache/Movie.en.srt", result[0].Path);
        Assert.True(result[0].IsEmbedded);
    }

    [Fact]
    public async Task GetSubtitles_Directory_KeepsCaptionSuffixedSidecarAlongsideEmbedded()
    {
        var mkvPath = Path.Combine(_tempDir, "Movie.mkv");
        await File.WriteAllTextAsync(mkvPath, string.Empty);
        await File.WriteAllTextAsync(
            Path.Combine(_tempDir, "Movie.en.forced.srt"),
            "1\n00:00:01,000 --> 00:00:02,000\nForced\n");

        _mkvExtractorMock
            .Setup(e => e.ExtractSubtitles(mkvPath, "Movie"))
            .ReturnsAsync(new List<Subtitles>
            {
                new() { Path = "/cache/Movie.en.srt", FileName = "Movie.en", Language = "en", Format = ".srt", Caption = "", IsEmbedded = true }
            });

        var result = await _service.GetSubtitles(_tempDir);

        Assert.Equal(2, result.Count);
        Assert.Contains(result, s => s.IsEmbedded && s.Language == "en");
        Assert.Contains(result, s => !s.IsEmbedded && s.Caption == "forced");
    }

    [Fact]
    public async Task GetSubtitles_Directory_AttributesEmbeddedTracksToCorrectEpisode()
    {
        var mkv1 = Path.Combine(_tempDir, "Show.S01E01.mkv");
        var mkv2 = Path.Combine(_tempDir, "Show.S01E02.mkv");
        await File.WriteAllTextAsync(mkv1, string.Empty);
        await File.WriteAllTextAsync(mkv2, string.Empty);

        _mkvExtractorMock
            .Setup(e => e.ExtractSubtitles(mkv1, "Show.S01E01"))
            .ReturnsAsync(new List<Subtitles>
            {
                new() { Path = "/cache/Show.S01E01.en.srt", FileName = "Show.S01E01.en", Language = "en", Format = ".srt", Caption = "", IsEmbedded = true }
            });
        _mkvExtractorMock
            .Setup(e => e.ExtractSubtitles(mkv2, "Show.S01E02"))
            .ReturnsAsync(new List<Subtitles>
            {
                new() { Path = "/cache/Show.S01E02.en.srt", FileName = "Show.S01E02.en", Language = "en", Format = ".srt", Caption = "", IsEmbedded = true }
            });

        var result = await _service.GetSubtitles(_tempDir);

        Assert.Equal(2, result.Count);
        Assert.Contains(result, s => s.FileName == "Show.S01E01.en");
        Assert.Contains(result, s => s.FileName == "Show.S01E02.en");
    }

    [Fact]
    public async Task GetSubtitles_Directory_ReturnsFilesystemOnlyWhenNoMkvFiles()
    {
        await File.WriteAllTextAsync(
            Path.Combine(_tempDir, "Movie.en.srt"),
            "1\n00:00:01,000 --> 00:00:02,000\nHello\n");

        var result = await _service.GetSubtitles(_tempDir);

        Assert.Single(result);
        Assert.False(result[0].IsEmbedded);
        _mkvExtractorMock.Verify(
            e => e.ExtractSubtitles(It.IsAny<string>(), It.IsAny<string>()),
            Times.Never);
    }

    [Fact]
    public async Task GetSubtitles_Directory_ReturnsEmptyForNonExistentDirectory()
    {
        var result = await _service.GetSubtitles(Path.Combine(_tempDir, "does-not-exist"));

        Assert.Empty(result);
    }

    public void Dispose()
    {
        if (Directory.Exists(_tempDir))
            Directory.Delete(_tempDir, recursive: true);
        GC.SuppressFinalize(this);
    }
}
```

- [ ] **Step 2: Run tests to verify they fail**

```bash
dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj --filter "FullyQualifiedName~DirectoryEmbeddedSubtitleTests" 2>&1 | tail -20
```
Expected: FAIL — compilation error, `ISubtitleService`/`SubtitleService` has no single-argument `GetSubtitles(string)` overload.

- [ ] **Step 3: Add the method signature to `ISubtitleService`**

In `Lingarr.Server/Interfaces/Services/ISubtitleService.cs`, immediately after the existing `GetSubtitles(string path, string fileName)` declaration (and its doc comment), insert:

```csharp
    /// <summary>
    /// Collects subtitles for every media file in a directory, merging embedded MKV tracks
    /// (extracted via <see cref="IMkvSubtitleExtractor"/>) with filesystem sidecar files.
    /// Embedded tracks take priority over a filesystem file for the same media file + language.
    /// </summary>
    /// <param name="path">The directory to scan (movie folder or show season folder).</param>
    /// <returns>Merged list of <see cref="Subtitles"/>, embedded entries flagged via IsEmbedded.</returns>
    Task<List<Subtitles>> GetSubtitles(string path);
```

- [ ] **Step 4: Implement `GetSubtitles(string path)` in `SubtitleService`**

In `Lingarr.Server/Services/SubtitleService.cs`, immediately after the closing brace of the existing `GetSubtitles(string path, string fileName)` method, insert:

```csharp
    /// <inheritdoc />
    public async Task<List<Subtitles>> GetSubtitles(string path)
    {
        if (!Directory.Exists(path))
        {
            return [];
        }

        var mkvFiles = Directory.GetFiles(path, "*.mkv", SearchOption.AllDirectories);
        var embeddedSubtitles = new List<Subtitles>();
        foreach (var mkvFile in mkvFiles)
        {
            var mediaFileName = Path.GetFileNameWithoutExtension(mkvFile);
            embeddedSubtitles.AddRange(await _mkvSubtitleExtractor.ExtractSubtitles(mkvFile, mediaFileName));
        }

        var fsSubtitles = await GetAllSubtitles(path);
        var embeddedKeys = embeddedSubtitles
            .Select(s => (s.FileName, s.Language))
            .ToHashSet();

        var remainingFsSubtitles = fsSubtitles
            .Where(s => !embeddedKeys.Contains((s.FileName, s.Language)));

        return embeddedSubtitles.Concat(remainingFsSubtitles).ToList();
    }
```

- [ ] **Step 5: Run tests to verify they pass**

```bash
dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj --filter "FullyQualifiedName~DirectoryEmbeddedSubtitleTests" 2>&1 | tail -20
```
Expected: 6 tests passing, 0 failing.

- [ ] **Step 6: Run the full backend test suite to confirm no regressions**

```bash
dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj 2>&1 | tail -20
```
Expected: all tests pass, 0 failing.

- [ ] **Step 7: Commit**

```bash
git add Lingarr.Server/Interfaces/Services/ISubtitleService.cs \
        Lingarr.Server/Services/SubtitleService.cs \
        Lingarr.Server.Tests/Services/SubtitleService/DirectoryEmbeddedSubtitleTests.cs
git commit -m "feat: add directory-level SubtitleService.GetSubtitles merging embedded MKV tracks"
```

---

## Task 3: Wire `MediaService.GetMovies` to embedded-aware subtitles

**Files:**
- Modify: `Lingarr.Server/Services/MediaService.cs`
- Create: `Lingarr.Server.Tests/Services/MediaServiceSubtitleTests.cs`

**Interfaces:**
- Consumes: `ISubtitleService.GetSubtitles(string path)` (Task 2).

- [ ] **Step 1: Write the failing test**

Create `Lingarr.Server.Tests/Services/MediaServiceSubtitleTests.cs`:

```csharp
using System;
using System.Collections.Generic;
using System.Threading.Tasks;
using Lingarr.Core.Data;
using Lingarr.Core.Entities;
using Lingarr.Server.Interfaces.Services;
using Lingarr.Server.Interfaces.Services.Integration;
using Lingarr.Server.Interfaces.Services.Sync;
using Lingarr.Server.Models.FileSystem;
using Lingarr.Server.Services;
using Microsoft.Data.Sqlite;
using Microsoft.EntityFrameworkCore;
using Microsoft.Extensions.Logging.Abstractions;
using Moq;
using Xunit;

namespace Lingarr.Server.Tests.Services;

public class MediaServiceSubtitleTests : IDisposable
{
    private readonly SqliteConnection _connection;
    private readonly LingarrDbContext _context;
    private readonly Mock<ISubtitleService> _subtitleServiceMock;
    private readonly MediaService _mediaService;

    public MediaServiceSubtitleTests()
    {
        _connection = new SqliteConnection("DataSource=:memory:");
        _connection.Open();

        var options = new DbContextOptionsBuilder<LingarrDbContext>()
            .UseSqlite(_connection)
            .Options;

        _context = new LingarrDbContext(options);
        _context.Database.EnsureCreated();

        _subtitleServiceMock = new Mock<ISubtitleService>();

        _mediaService = new MediaService(
            _context,
            _subtitleServiceMock.Object,
            new Mock<ISonarrService>().Object,
            new Mock<IShowSyncService>().Object,
            new Mock<IRadarrService>().Object,
            new Mock<IMovieSyncService>().Object,
            new Mock<ISettingService>().Object,
            NullLogger<MediaService>.Instance);
    }

    public void Dispose()
    {
        _context.Dispose();
        _connection.Dispose();
    }

    [Fact]
    public async Task GetMovies_UsesGetSubtitles_IncludingEmbeddedTracks()
    {
        var movie = new Movie
        {
            RadarrId = 1,
            Title = "Embedded Movie",
            FileName = "Movie",
            Path = "/media/Movie",
            DateAdded = DateTime.UtcNow
        };
        _context.Movies.Add(movie);
        await _context.SaveChangesAsync();

        _subtitleServiceMock
            .Setup(s => s.GetSubtitles("/media/Movie"))
            .ReturnsAsync(new List<Subtitles>
            {
                new() { Path = "/cache/Movie.en.srt", FileName = "Movie.en", Language = "en", Format = ".srt", Caption = "", IsEmbedded = true }
            });

        var result = await _mediaService.GetMovies(null, null, true, 1, 10);

        var returnedMovie = Assert.Single(result.Items);
        var subtitle = Assert.Single(returnedMovie.Subtitles);
        Assert.True(subtitle.IsEmbedded);
        Assert.Equal("en", subtitle.Language);

        _subtitleServiceMock.Verify(s => s.GetSubtitles("/media/Movie"), Times.Once);
        _subtitleServiceMock.Verify(s => s.GetAllSubtitles(It.IsAny<string>()), Times.Never);
    }
}
```

- [ ] **Step 2: Run test to verify it fails**

```bash
dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj --filter "FullyQualifiedName~MediaServiceSubtitleTests" 2>&1 | tail -20
```
Expected: FAIL — the mock's `GetSubtitles("/media/Movie")` is never called (production code still calls `GetAllSubtitles`), so the returned movie has no subtitles / the `Verify` call fails.

- [ ] **Step 3: Wire `GetMovies` to the new method**

In `Lingarr.Server/Services/MediaService.cs`, replace:
```csharp
            var subtitles = await _subtitleService.GetAllSubtitles(movie.Path);
```
With:
```csharp
            var subtitles = await _subtitleService.GetSubtitles(movie.Path);
```

- [ ] **Step 4: Run test to verify it passes**

```bash
dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj --filter "FullyQualifiedName~MediaServiceSubtitleTests" 2>&1 | tail -20
```
Expected: PASS.

- [ ] **Step 5: Run the full backend test suite to confirm no regressions**

```bash
dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj 2>&1 | tail -20
```
Expected: all tests pass, 0 failing.

- [ ] **Step 6: Commit**

```bash
git add Lingarr.Server/Services/MediaService.cs \
        Lingarr.Server.Tests/Services/MediaServiceSubtitleTests.cs
git commit -m "feat: include embedded MKV subtitles in movie list responses"
```

---

## Task 4: Wire `SubtitleController.GetAllSubtitles` to embedded-aware subtitles

**Files:**
- Modify: `Lingarr.Server/Controllers/SubtitleController.cs`
- Create: `Lingarr.Server.Tests/Controllers/SubtitleControllerTests.cs`

**Interfaces:**
- Consumes: `ISubtitleService.GetSubtitles(string path)` (Task 2). This is the endpoint `SeasonTable.vue` calls (`POST /api/subtitle/all`) when a season row is expanded.

- [ ] **Step 1: Write the failing test**

Create `Lingarr.Server.Tests/Controllers/SubtitleControllerTests.cs`:

```csharp
using System.Collections.Generic;
using System.Threading.Tasks;
using Lingarr.Server.Controllers;
using Lingarr.Server.Interfaces.Services;
using Lingarr.Server.Models;
using Lingarr.Server.Models.FileSystem;
using Microsoft.AspNetCore.Mvc;
using Moq;
using Xunit;

namespace Lingarr.Server.Tests.Controllers;

public class SubtitleControllerTests
{
    [Fact]
    public async Task GetAllSubtitles_ReturnsSubtitlesFromGetSubtitles_IncludingEmbedded()
    {
        var subtitleServiceMock = new Mock<ISubtitleService>();
        subtitleServiceMock
            .Setup(s => s.GetSubtitles("/media/Show/Season 01"))
            .ReturnsAsync(new List<Subtitles>
            {
                new() { Path = "/cache/Ep01.en.srt", FileName = "Ep01.en", Language = "en", Format = ".srt", Caption = "", IsEmbedded = true }
            });

        var controller = new SubtitleController(subtitleServiceMock.Object);

        var response = await controller.GetAllSubtitles(new SubtitlePath { Path = "/media/Show/Season 01" });

        var okResult = Assert.IsType<OkObjectResult>(response.Result);
        var subtitles = Assert.IsType<List<Subtitles>>(okResult.Value);
        var subtitle = Assert.Single(subtitles);
        Assert.True(subtitle.IsEmbedded);

        subtitleServiceMock.Verify(s => s.GetSubtitles("/media/Show/Season 01"), Times.Once);
        subtitleServiceMock.Verify(s => s.GetAllSubtitles(It.IsAny<string>()), Times.Never);
    }
}
```

- [ ] **Step 2: Run test to verify it fails**

```bash
dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj --filter "FullyQualifiedName~SubtitleControllerTests" 2>&1 | tail -20
```
Expected: FAIL — production code still calls `GetAllSubtitles`, so the `GetSubtitles` mock setup is never hit and the `Verify` call fails.

- [ ] **Step 3: Wire the controller action to the new method**

In `Lingarr.Server/Controllers/SubtitleController.cs`, replace:
```csharp
    [HttpPost("all")]
    public async Task<ActionResult<List<Subtitles>>> GetAllSubtitles([FromBody] SubtitlePath subtitlePath)
    {
        var value = await _subtitleService.GetAllSubtitles(subtitlePath.Path);
        return Ok(value);
    }
```
With:
```csharp
    [HttpPost("all")]
    public async Task<ActionResult<List<Subtitles>>> GetAllSubtitles([FromBody] SubtitlePath subtitlePath)
    {
        var value = await _subtitleService.GetSubtitles(subtitlePath.Path);
        return Ok(value);
    }
```

- [ ] **Step 4: Run test to verify it passes**

```bash
dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj --filter "FullyQualifiedName~SubtitleControllerTests" 2>&1 | tail -20
```
Expected: PASS.

- [ ] **Step 5: Run the full backend test suite to confirm no regressions**

```bash
dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj 2>&1 | tail -20
```
Expected: all tests pass, 0 failing.

- [ ] **Step 6: Commit**

```bash
git add Lingarr.Server/Controllers/SubtitleController.cs \
        Lingarr.Server.Tests/Controllers/SubtitleControllerTests.cs
git commit -m "feat: include embedded MKV subtitles in show season subtitle responses"
```

---

## Task 5: Add `isEmbedded` to the frontend `ISubtitle` type

**Files:**
- Modify: `Lingarr.Client/src/ts/subtitle.ts`

**Interfaces:**
- Produces: `ISubtitle.isEmbedded: boolean` — Tasks 6 and 7 read this field.

- [ ] **Step 1: Add the field**

In `Lingarr.Client/src/ts/subtitle.ts`, replace:
```ts
export interface ISubtitle {
    path: string
    language: string
    fileName: string
    format: string
    caption: string
}
```
With:
```ts
export interface ISubtitle {
    path: string
    language: string
    fileName: string
    format: string
    caption: string
    isEmbedded: boolean
}
```

- [ ] **Step 2: Verify the project still type-checks**

```bash
cd /Users/mmaquiel/Developer/lingarr/Lingarr.Client && npx vue-tsc --noEmit
```
Expected: no new type errors introduced by this change (existing unrelated errors, if any, are out of scope).

- [ ] **Step 3: Commit**

```bash
git add Lingarr.Client/src/ts/subtitle.ts
git commit -m "feat: add isEmbedded field to ISubtitle type"
```

---

## Task 6: Distinct badge color for embedded subtitles — Movies list

**Files:**
- Modify: `Lingarr.Client/src/pages/MoviePage.vue`

**Interfaces:**
- Consumes: `ISubtitle.isEmbedded` (Task 5), `BadgeComponent`'s `classes?: string` prop (`Lingarr.Client/src/components/common/BadgeComponent.vue`) — passing `undefined` falls back to the component's own default classes.

- [ ] **Step 1: Add conditional badge classes**

In `Lingarr.Client/src/pages/MoviePage.vue`, replace:
```html
                            <BadgeComponent>
                                {{ subtitle.language.toUpperCase() }}
                                <span v-if="subtitle.caption" class="text-primary-content/50">
                                    - {{ subtitle.caption.toUpperCase() }}
                                </span>
                            </BadgeComponent>
```
With:
```html
                            <BadgeComponent
                                :classes="
                                    subtitle.isEmbedded
                                        ? 'cursor-pointer text-accent-content border-accent bg-accent'
                                        : undefined
                                ">
                                {{ subtitle.language.toUpperCase() }}
                                <span v-if="subtitle.caption" class="text-primary-content/50">
                                    - {{ subtitle.caption.toUpperCase() }}
                                </span>
                            </BadgeComponent>
```

- [ ] **Step 2: Verify the project still type-checks**

```bash
cd /Users/mmaquiel/Developer/lingarr/Lingarr.Client && npx vue-tsc --noEmit
```
Expected: no new type errors.

- [ ] **Step 3: Commit**

```bash
git add Lingarr.Client/src/pages/MoviePage.vue
git commit -m "feat: distinguish embedded subtitle pills with accent color on movies list"
```

---

## Task 7: Distinct badge color for embedded subtitles — TV Shows episode list

**Files:**
- Modify: `Lingarr.Client/src/components/features/show/EpisodeTable.vue`

**Interfaces:**
- Consumes: `ISubtitle.isEmbedded` (Task 5), same `BadgeComponent` prop pattern as Task 6.

- [ ] **Step 1: Add conditional badge classes**

In `Lingarr.Client/src/components/features/show/EpisodeTable.vue`, replace:
```html
                        <BadgeComponent>
                            {{ subtitle.language.toUpperCase() }}
                            <span v-if="subtitle.caption" class="text-primary-content/50">
                                - {{ subtitle.caption.toUpperCase() }}
                            </span>
                        </BadgeComponent>
```
With:
```html
                        <BadgeComponent
                            :classes="
                                subtitle.isEmbedded
                                    ? 'cursor-pointer text-accent-content border-accent bg-accent'
                                    : undefined
                            ">
                            {{ subtitle.language.toUpperCase() }}
                            <span v-if="subtitle.caption" class="text-primary-content/50">
                                - {{ subtitle.caption.toUpperCase() }}
                            </span>
                        </BadgeComponent>
```

- [ ] **Step 2: Verify the project still type-checks**

```bash
cd /Users/mmaquiel/Developer/lingarr/Lingarr.Client && npx vue-tsc --noEmit
```
Expected: no new type errors.

- [ ] **Step 3: Commit**

```bash
git add Lingarr.Client/src/components/features/show/EpisodeTable.vue
git commit -m "feat: distinguish embedded subtitle pills with accent color on show episode list"
```

---

## Task 8: Full verification

**Files:** none (verification only)

- [ ] **Step 1: Run the full backend test suite**

```bash
dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj 2>&1 | tail -30
```
Expected: all tests pass, 0 failing.

- [ ] **Step 2: Run frontend type-check and lint**

```bash
cd /Users/mmaquiel/Developer/lingarr/Lingarr.Client && npx vue-tsc --noEmit && npx oxlint ./src
```
Expected: no errors.

- [ ] **Step 3: Manually verify in the browser**

Use the project's `run` skill (or start the backend with `dotnet run --project Lingarr.Server` and the frontend with `npm run dev` inside `Lingarr.Client`) against a media library containing at least one movie or episode with an `.mkv` file that has embedded subtitle tracks:

- On the Movies list, confirm embedded subtitle pills render with the solid accent-colored style (`bg-accent`) and sidecar-file pills keep the default subdued style (`bg-secondary`).
- Expand a TV show season containing an MKV episode and confirm the same distinction appears in the episode table.
- Click an embedded-only pill (a language with no matching sidecar file) and confirm it still successfully starts a translation job (no missing-file error) — this confirms the extracted file is on disk before the pill reaches the UI.

- [ ] **Step 4: Report results**

Summarize pass/fail for each of the above checks. If anything fails, stop and fix before considering the feature complete — do not mark this task done on partial verification.
