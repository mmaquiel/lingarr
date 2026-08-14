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
