using System;
using System.IO;
using System.Threading.Tasks;
using Lingarr.Core.Entities;
using Lingarr.Core.Enum;
using Lingarr.Server.Interfaces.Services;
using Lingarr.Server.Interfaces.Services.Integration;
using Lingarr.Server.Interfaces.Services.Sync;
using Lingarr.Server.Jobs;
using Lingarr.Server.Models.FileSystem;
using Lingarr.Server.Models.Integrations;
using Lingarr.Server.Models.Webhooks;
using Lingarr.Server.Services;
using Lingarr.Server.Services.Sync;
using Lingarr.Server.Tests.Services.MediaSubtitleProcessor;
using Microsoft.Extensions.Configuration;
using Microsoft.Extensions.Logging.Abstractions;
using Moq;
using Xunit;

namespace Lingarr.Server.Tests.Jobs;

public class WebhookJobTests : MediaSubtitleProcessorTestBase
{
    [Theory]
    [InlineData(MediaType.Movie)]
    [InlineData(MediaType.Episode)]
    public async Task Import_QueuesEmbeddedAssTranslationUsingRefreshedMedia(MediaType mediaType)
    {
        var directory = Directory.CreateTempSubdirectory();
        try
        {
            var mediaPath = Path.Combine(directory.FullName, "Imported.mkv");
            await File.WriteAllTextAsync(mediaPath, "", TestContext.Current.CancellationToken);

            var extractedPath = Path.Combine(directory.FullName, "cache", "Imported.en.ass");
            var extractor = new Mock<IMkvSubtitleExtractor>();
            extractor.Setup(s => s.ExtractSubtitles(mediaPath, "Imported"))
                .ReturnsAsync([new Subtitles
                {
                    Path = extractedPath, FileName = "Imported.en", Language = "en",
                    Format = ".ass", Caption = "", IsEmbedded = true
                }]);

            SetupStandardSettings();
            var subtitleService = new SubtitleService(NullLogger<SubtitleService>.Instance,
                new LanguageCodeService(), extractor.Object, new ConfigurationBuilder().Build());
            var processor = new Lingarr.Server.Services.MediaSubtitleProcessor(
                TranslationRequestServiceMock.Object, LoggerMock.Object, SettingServiceMock.Object,
                subtitleService, DbContext);

            var radarr = new Mock<IRadarrService>();
            var sonarr = new Mock<ISonarrService>();
            var paths = new PathConversionService(DbContext);
            var images = Mock.Of<IImageSync>();
            var movieSync = new MovieSyncService(DbContext,
                new MovieSync(DbContext, paths, NullLogger<MovieSync>.Instance, images),
                NullLogger<MovieSyncService>.Instance);
            var showSync = new ShowSyncService(DbContext, new ShowSync(DbContext, images),
                new SeasonSync(DbContext, sonarr.Object, paths, NullLogger<SeasonSync>.Instance),
                new EpisodeSync(sonarr.Object, paths), NullLogger<ShowSyncService>.Instance);
            var mediaService = new MediaService(DbContext, subtitleService, sonarr.Object, showSync,
                radarr.Object, movieSync, SettingServiceMock.Object, NullLogger<MediaService>.Instance);
            var job = new WebhookJob(DbContext, mediaService, processor, NullLogger<WebhookJob>.Instance);

            if (mediaType == MediaType.Movie)
            {
                await CreateTestMovie("Old");
                radarr.Setup(s => s.GetMovie(1)).ReturnsAsync(new RadarrMovie
                {
                    Id = 1, Title = "Movie", Path = directory.FullName, RootFolderPath = directory.FullName,
                    Added = DateTime.UtcNow.ToString("O"), HasFile = true, MovieFile = new() { Path = mediaPath }
                });
                await job.ProcessRadarrWebhook(new RadarrWebhookPayload { Movie = new() { Id = 1 } });
            }
            else
            {
                DbContext.Shows.Add(new Show
                {
                    SonarrId = 1, Title = "Show", Path = directory.FullName, DateAdded = DateTime.UtcNow
                });
                await DbContext.SaveChangesAsync(TestContext.Current.CancellationToken);

                sonarr.Setup(s => s.GetShow(1)).ReturnsAsync(new SonarrShow
                {
                    Id = 1, Title = "Show", Path = directory.FullName, Added = DateTime.UtcNow.ToString("O"),
                    SeasonFolder = true, Seasons = [new SonarrSeason { SeasonNumber = 1 }]
                });
                sonarr.Setup(s => s.GetEpisodes(1, 1)).ReturnsAsync([new SonarrEpisode
                {
                    Id = 2, Title = "Episode", SeasonNumber = 1, EpisodeNumber = 1, HasFile = true
                }]);
                sonarr.Setup(s => s.GetEpisodePath(2)).ReturnsAsync(new SonarrEpisodePath
                {
                    EpisodeFile = new() { Path = mediaPath, DateAdded = DateTime.UtcNow }
                });
                await job.ProcessSonarrWebhook(new SonarrWebhookPayload
                {
                    Series = new() { Id = 1 }, Episodes = [new SonarrWebhookEpisode { Id = 2 }]
                });
            }

            TranslationRequestServiceMock.Verify(s => s.CreateRequest(It.Is<TranslateAbleSubtitle>(request =>
                request.MediaType == mediaType && request.SubtitlePath == extractedPath &&
                request.SubtitleFormat == ".ass" && request.SourceLanguage == "en" &&
                request.TargetLanguage == "ro")), Times.Once);
        }
        finally
        {
            directory.Delete(recursive: true);
        }
    }
}
