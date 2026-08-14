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
