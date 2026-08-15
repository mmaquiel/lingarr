using System.IO;
using Lingarr.Server.Interfaces.Services;
using Lingarr.Server.Services;
using Microsoft.Extensions.Configuration;
using Microsoft.Extensions.Logging;
using Moq;
using Xunit;

namespace Lingarr.Server.Tests.Services.SubtitleService;

public class CreateFilePathTests
{
    private const string CacheRoot = "/app/subtitle-cache";
    private readonly Lingarr.Server.Services.SubtitleService _service;

    public CreateFilePathTests()
    {
        var loggerMock = new Mock<ILogger<Lingarr.Server.Services.SubtitleService>>();
        var languageCodeService = new LanguageCodeService();
        var mkvExtractorMock = new Mock<IMkvSubtitleExtractor>();
        var configMock = new Mock<IConfiguration>();
        configMock.Setup(c => c["SubtitleCache:RootPath"]).Returns(CacheRoot);

        _service = new Lingarr.Server.Services.SubtitleService(
            loggerMock.Object, languageCodeService, mkvExtractorMock.Object, configMock.Object);
    }

    [Fact]
    public void CreateFilePath_KeepsDirectoryForSidecarSubtitle()
    {
        var originalPath = Path.Combine("/media", "movies", "Movie (2023)", "Movie.en.srt");

        var result = _service.CreateFilePath(originalPath, "nl", string.Empty);

        Assert.Equal(Path.Combine("/media", "movies", "Movie (2023)"), Path.GetDirectoryName(result));
        Assert.Equal("Movie.nl.srt", Path.GetFileName(result));
    }

    [Fact]
    public void CreateFilePath_MapsCacheRootedEmbeddedSubtitleBackToMediaDirectory()
    {
        var originalPath = Path.Combine(CacheRoot, "media", "movies", "Movie (2023)", "Movie.en.srt");

        var result = _service.CreateFilePath(originalPath, "nl", string.Empty);

        Assert.Equal(Path.Combine("/media", "movies", "Movie (2023)"), Path.GetDirectoryName(result));
        Assert.Equal("Movie.nl.srt", Path.GetFileName(result));
        Assert.DoesNotContain(CacheRoot, result);
    }

    [Fact]
    public void CreateFilePath_KeepsCaptionAndTagForCacheRootedSubtitle()
    {
        var originalPath = Path.Combine(CacheRoot, "media", "tv", "Show", "Show.S01E01.en.forced.srt");

        var result = _service.CreateFilePath(originalPath, "nl", "lingarr");

        Assert.Equal(Path.Combine("/media", "tv", "Show"), Path.GetDirectoryName(result));
        Assert.Equal("Show.S01E01.nl.forced.lingarr.srt", Path.GetFileName(result));
    }

    [Fact]
    public void CreateFilePath_KeepsDirectorySharingAPrefixWithTheCacheRoot()
    {
        var siblingRoot = CacheRoot + "-old";
        var originalPath = Path.Combine(siblingRoot, "media", "movies", "Movie (2023)", "Movie.en.srt");

        var result = _service.CreateFilePath(originalPath, "nl", string.Empty);

        Assert.Equal(Path.Combine(siblingRoot, "media", "movies", "Movie (2023)"), Path.GetDirectoryName(result));
        Assert.Equal("Movie.nl.srt", Path.GetFileName(result));
    }
}
