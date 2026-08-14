using System;
using System.Collections.Generic;
using System.IO;
using System.Threading.Tasks;
using Lingarr.Server.Interfaces.Services;
using Lingarr.Server.Models.FileSystem;
using Lingarr.Server.Services;
using Microsoft.Extensions.Configuration;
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
        var configMock = new Mock<IConfiguration>();
        configMock.Setup(c => c["SubtitleCache:RootPath"]).Returns("/app/subtitle-cache");
        _service = new Lingarr.Server.Services.SubtitleService(
            loggerMock.Object, languageCodeService, _mkvExtractorMock.Object, configMock.Object);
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
    public async Task GetSubtitles_Directory_EmbeddedWinsOverDifferentlySpelledLanguageSidecar()
    {
        var mkvPath = Path.Combine(_tempDir, "Movie.mkv");
        await File.WriteAllTextAsync(mkvPath, string.Empty);
        // Three letter language code sidecar, a common Bazarr/manual download convention
        await File.WriteAllTextAsync(
            Path.Combine(_tempDir, "Movie.eng.srt"),
            "1\n00:00:01,000 --> 00:00:02,000\nFilesystem\n");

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
        Assert.Equal("/cache/Movie.en.srt", result[0].Path);
    }

    [Fact]
    public async Task GetSubtitles_Directory_KeepsSidecarForEpisodeWithoutEmbeddedTrack()
    {
        var mkvPath = Path.Combine(_tempDir, "Show.S01E01.mkv");
        await File.WriteAllTextAsync(mkvPath, string.Empty);
        await File.WriteAllTextAsync(
            Path.Combine(_tempDir, "Show.S01E02.en.srt"),
            "1\n00:00:01,000 --> 00:00:02,000\nEpisode two\n");

        _mkvExtractorMock
            .Setup(e => e.ExtractSubtitles(mkvPath, "Show.S01E01"))
            .ReturnsAsync(new List<Subtitles>
            {
                new() { Path = "/cache/Show.S01E01.en.srt", FileName = "Show.S01E01.en", Language = "en", Format = ".srt", Caption = "", IsEmbedded = true }
            });

        var result = await _service.GetSubtitles(_tempDir);

        Assert.Equal(2, result.Count);
        Assert.Contains(result, s => s.IsEmbedded && s.FileName == "Show.S01E01.en");
        Assert.Contains(result, s => !s.IsEmbedded && s.FileName == "Show.S01E02.en");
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
